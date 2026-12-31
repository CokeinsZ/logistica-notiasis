//! La sincronización con Dropi de punta a punta (DRO-01 a DRO-14) contra el simulador, servido en un puerto
//! local: las cuentas se conectan por la API, la cola real corre los trabajos del worker y lo que llega a
//! «Dropi» se mide en el simulador. `dropi` (API y worker) y el simulador comparten un reloj que avanza a mano;
//! la ventana del límite se acorta a 2 s en los dos lados.

#![allow(clippy::unwrap_used)]

mod comun;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app::reacciones::{AlCambiarEstadoApp, DirectorioDeEmpresasApp};
use axum::http::{Method, StatusCode};
use comun::{CLAVE_CIFRADO, Entorno, Persona};
use dropi::api::{
    Cifrador, ClienteDropi, Limitador, PiezasDeSincronizacion, Presupuesto, Reintentos, SincronizacionDropi,
    Topes,
};
use dropi::simulador::{Simulador, hora_de_colombia};
use jiff::civil::{Date, date};
use jiff::{SignedDuration, Timestamp, ToSpan};
use nucleo::Reloj;
use serde_json::{Value, json};
use trabajos::Cola;

/// «Hoy» en las pruebas: un jueves a las 10:00 de Bogotá (de día: corren pendientes, nuevos y cambios).
const HOY: Date = date(2026, 12, 3);
/// La ventana del límite, en el simulador y en el limitador.
const VENTANA: Duration = Duration::from_secs(2);
/// Holgura al medir ventanas en el simulador: una petición autorizada puede llegar unos milisegundos tarde.
const HOLGURA: Duration = Duration::from_millis(300);

#[derive(Debug)]
struct RelojDePrueba(Mutex<Timestamp>);

impl Reloj for RelojDePrueba {
    fn ahora(&self) -> Timestamp {
        *self.0.lock().unwrap()
    }
}

impl RelojDePrueba {
    fn avanzar(&self, minutos: i64) {
        let mut ahora = self.0.lock().unwrap();
        *ahora = ahora.checked_add(SignedDuration::from_mins(minutos)).unwrap();
    }
}

/// La aplicación, el simulador y el reloj de una prueba.
struct Prueba {
    e: Entorno,
    reloj: Arc<RelojDePrueba>,
    simulador: Simulador,
    url: String,
}

/// El worker de Dropi: la cola con sus manejadores y el planificador.
struct Worker {
    sincronizacion: SincronizacionDropi,
    cola: Cola,
}

/// Topes holgados para las pruebas que no miden el límite.
fn holgados() -> Topes {
    Topes {
        por_cuenta: 30,
        global: 90,
        ventana: VENTANA,
        minimo_restante: 20,
    }
}

/// Sin presupuesto que corte la vuelta (las pruebas que no lo miden).
fn sin_corte() -> Presupuesto {
    Presupuesto {
        paginas: 500,
        tiempo: Duration::from_secs(120),
    }
}

async fn preparar() -> Prueba {
    let reloj = Arc::new(RelojDePrueba(Mutex::new(hora_de_colombia(HOY, 10, 0))));
    let e = Entorno::con_reloj_de_dropi(reloj.clone()).await;
    let simulador = Simulador::nuevo(reloj.clone()).con_ventana(VENTANA);
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", escucha.local_addr().unwrap());
    let rutas = simulador.rutas();
    tokio::spawn(async move { axum::serve(escucha, rutas).await.unwrap() });
    Prueba {
        e,
        reloj,
        simulador,
        url,
    }
}

impl Prueba {
    /// Un worker con su propio limitador (como un proceso recién arrancado).
    fn worker(&self, topes: Topes, presupuesto: Presupuesto) -> Worker {
        let reintentos = Reintentos {
            esperas: vec![Duration::from_millis(20); 2],
            maxima: Duration::from_millis(100),
        };
        let sincronizacion = SincronizacionDropi::nueva(PiezasDeSincronizacion {
            pool: self.e.base.app.clone(),
            cliente: ClienteDropi::nuevo(Some(self.url.clone()), reintentos).unwrap(),
            limitador: Arc::new(Limitador::nuevo(topes)),
            cifrador: Arc::new(Cifrador::nuevo(CLAVE_CIFRADO, 1, None).unwrap()),
            empresas: Arc::new(DirectorioDeEmpresasApp),
            al_cambiar: Arc::new(AlCambiarEstadoApp),
            reloj: self.reloj.clone(),
            presupuesto,
        });
        let cola = sincronizacion
            .manejadores()
            .into_iter()
            .fold(Cola::nueva(self.e.base.app.clone(), "prueba"), Cola::con);
        Worker { sincronizacion, cola }
    }

    /// Conecta una cuenta de Colombia por la API y devuelve su número.
    async fn conectar(
        &self,
        quien: &Persona,
        nombre: &str,
        token: &str,
        historial_desde: Option<&str>,
    ) -> i64 {
        let cuerpo =
            json!({ "nombre": nombre, "pais": "CO", "token": token, "historial_desde": historial_desde });
        let r = self
            .e
            .pedir(Method::POST, "/api/v1/dropi/cuentas", Some(cuerpo), Some(quien))
            .await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
        r.cuerpo["id"].as_i64().unwrap()
    }

    async fn cuenta(&self, quien: &Persona, id: i64) -> Value {
        let r = self
            .e
            .pedir(Method::GET, "/api/v1/dropi/cuentas", None, Some(quien))
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        r.cuerpo
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .cloned()
            .unwrap()
    }

    async fn estado(&self, quien: &Persona) -> Value {
        let r = self
            .e
            .pedir(Method::GET, "/api/v1/dropi/estado", None, Some(quien))
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        r.cuerpo
    }

    /// Las vueltas de la cuenta, de la más nueva a la más vieja.
    async fn ejecuciones(&self, quien: &Persona, cuenta: i64) -> Vec<Value> {
        let ruta = format!("/api/v1/dropi/ejecuciones?cuenta={cuenta}");
        let r = self.e.pedir(Method::GET, &ruta, None, Some(quien)).await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        r.cuerpo.as_array().unwrap().clone()
    }

    /// Los números de Dropi de los pedidos vigentes (sin retirar) de la empresa.
    async fn guardados(&self, empresa: i64) -> HashSet<i64> {
        sqlx::query_scalar(
            "SELECT id_externo FROM pedidos.pedido WHERE empresa_id = $1 AND retirado_en IS NULL",
        )
        .bind(empresa)
        .fetch_all(&self.e.base.propietario)
        .await
        .unwrap()
        .into_iter()
        .collect()
    }

    /// El estado de Dropi guardado de un pedido (aunque esté retirado).
    async fn estado_de(&self, empresa: i64, id_externo: i64) -> Option<String> {
        sqlx::query_scalar(
            "SELECT e.nombre FROM pedidos.pedido p \
             JOIN pedidos.estado_externo e ON e.empresa_id = p.empresa_id AND e.id = p.estado_externo_id \
             WHERE p.empresa_id = $1 AND p.id_externo = $2",
        )
        .bind(empresa)
        .bind(id_externo)
        .fetch_optional(&self.e.base.propietario)
        .await
        .unwrap()
    }

    /// Cuántos pedidos esperan para traerse uno por uno.
    async fn por_verificar(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM dropi.refresco")
            .fetch_one(&self.e.base.propietario)
            .await
            .unwrap()
    }

    /// Los pedidos que el simulador tiene de un token, creados entre esos días.
    fn en_dropi(&self, token: &str, desde: Date, hasta: Date) -> HashSet<i64> {
        let mut pedidos = HashSet::new();
        let mut dia = desde;
        while dia <= hasta {
            pedidos.extend(self.simulador.pedidos_del_dia(token, dia));
            dia = dia.tomorrow().unwrap();
        }
        pedidos
    }

    /// Los títulos de los avisos de una persona, con su enlace.
    async fn avisos(&self, quien: &Persona) -> Vec<(String, Option<String>)> {
        sqlx::query_as("SELECT titulo, enlace FROM notificaciones.aviso WHERE usuario_id = $1 ORDER BY id")
            .bind(quien.id)
            .fetch_all(&self.e.base.propietario)
            .await
            .unwrap()
    }

    /// DIN-03 · Apaga el detalle de la cuenta (como si acabara de correr, para siempre): las pruebas de los refrescos
    /// cuentan sus peticiones, y el detalle también pide pedidos uno por uno.
    async fn sin_detalle(&self, cuenta: i64) {
        sqlx::query("UPDATE dropi.cuenta SET detalle_en = '2999-01-01T00:00:00Z' WHERE id = $1")
            .bind(cuenta)
            .execute(&self.e.base.propietario)
            .await
            .unwrap();
    }

    /// LOG-05 · El primer día desde el que están todos los pedidos de la cuenta.
    async fn completa_desde(&self, cuenta: i64) -> Date {
        let dia: String = sqlx::query_scalar("SELECT completa_desde::text FROM dropi.cuenta WHERE id = $1")
            .bind(cuenta)
            .fetch_one(&self.e.base.propietario)
            .await
            .unwrap();
        dia.parse().unwrap()
    }

    async fn terminar(self) {
        self.e.terminar().await;
    }
}

impl Worker {
    /// Atiende la cola con varios carriles a la vez hasta vaciarla, como el worker.
    async fn atender(&self, carriles: usize) {
        let mut tareas = tokio::task::JoinSet::new();
        for _ in 0..carriles {
            let cola = self.cola.clone();
            tareas.spawn(async move { while cola.procesar_uno().await.unwrap() {} });
        }
        while let Some(tarea) = tareas.join_next().await {
            tarea.unwrap();
        }
    }

    /// El planificador y luego la cola. Devuelve cuántas vueltas encoló el planificador.
    async fn vuelta(&self, carriles: usize) -> u32 {
        let encoladas = self.sincronizacion.planificar().await.unwrap();
        self.atender(carriles).await;
        encoladas
    }
}

/// Lo más que llegó al simulador en cualquier ventana (un poco más corta que la del límite, por la holgura).
fn maximo_en_ventana(instantes: &[Instant]) -> usize {
    let ventana = VENTANA - HOLGURA;
    let mut maximo = 0;
    let mut desde = 0;
    for (hasta, t) in instantes.iter().enumerate() {
        while t.duration_since(instantes[desde]) >= ventana {
            desde += 1;
        }
        maximo = maximo.max(hasta - desde + 1);
    }
    maximo
}

#[tokio::test]
async fn tres_empresas_sincronizan_a_la_vez_sin_pasar_el_limite_global() {
    let p = preparar().await;
    // Cada cuenta puede 2 peticiones por ventana; entre todas, 4: con tres a la vez manda el tope global. Son topes
    // bajos a propósito: las tres piden más rápido que eso aunque la máquina esté cargada (registrar una página de 100
    // pedidos tarda menos de un segundo; con 4 por ventana, en una máquina cargada a veces no hacía falta esperar).
    const POR_CUENTA: usize = 2;
    const GLOBAL: usize = 4;
    let topes = Topes {
        por_cuenta: POR_CUENTA,
        global: GLOBAL,
        ventana: VENTANA,
        minimo_restante: 20,
    };
    let worker = p.worker(topes, Presupuesto::default());
    let mut empresas = Vec::new();
    for n in 1..=3 {
        let dueno =
            p.e.empresa_con_propietario(&format!("Empresa {n}"), &format!("dueno{n}"))
                .await;
        // 230 pedidos por día: varias páginas por estrategia.
        let token = format!("sim-grande-empresa-{n}-0001");
        let cuenta = p.conectar(&dueno, "Tienda principal", &token, None).await;
        empresas.push((dueno, token, cuenta));
    }

    assert_eq!(worker.vuelta(3).await, 3, "una vuelta por cuenta");

    // Los límites, medidos donde llegan las peticiones.
    let todas = p.simulador.todas_las_peticiones();
    assert!(
        todas.len() > 2 * GLOBAL,
        "la prueba necesita varias ventanas: {}",
        todas.len()
    );
    assert!(
        maximo_en_ventana(&todas) <= GLOBAL,
        "pasó el tope global: {}",
        maximo_en_ventana(&todas)
    );
    let mut primeras = Vec::new();
    let mut ultimas = Vec::new();
    for (_, token, _) in &empresas {
        let suyas = p.simulador.peticiones(token);
        assert!(
            maximo_en_ventana(&suyas) <= POR_CUENTA,
            "pasó el tope por cuenta: {token}"
        );
        // La primera es la prueba del asistente, antes de las vueltas.
        primeras.push(suyas[1]);
        ultimas.push(*suyas.last().unwrap());
    }
    // Turnos: las tres pidieron a la vez; ninguna terminó antes de que empezaran las demás.
    assert!(
        primeras.iter().max() < ultimas.iter().min(),
        "las cuentas no se turnaron"
    );

    let mut esperas = 0;
    for (dueno, token, cuenta) in &empresas {
        let empresa = dueno.empresa.unwrap();
        let guardados = p.guardados(empresa).await;
        // Todos los creados hoy; nada que no sea de su token (los cambios traen pedidos de días atrás).
        let de_hoy = p.en_dropi(token, HOY, HOY);
        assert!(!de_hoy.is_empty() && de_hoy.is_subset(&guardados), "{token}");
        let suyos = p.en_dropi(token, HOY.checked_sub(15.days()).unwrap(), HOY);
        assert!(
            guardados.is_subset(&suyos),
            "{token} tiene pedidos que no son suyos"
        );

        let ejecuciones = p.ejecuciones(dueno, *cuenta).await;
        assert_eq!(ejecuciones.len(), 1);
        let vuelta = &ejecuciones[0];
        assert_eq!(vuelta["estado"], "exitosa", "{vuelta}");
        assert_eq!(vuelta["estrategias"], json!(["pendientes", "nuevos", "cambios"]));
        assert_eq!(
            vuelta["pedidos_nuevos"].as_u64().unwrap() as usize,
            guardados.len()
        );
        // Todas sus peticiones, menos la prueba del token que hace el asistente al conectar.
        let peticiones = vuelta["peticiones"].as_u64().unwrap() as usize;
        assert_eq!(peticiones + 1, p.simulador.peticiones(token).len());
        // Cuál de las tres espera depende del ritmo de cada una; que el límite actuó, no.
        esperas += vuelta["esperas_por_limite"].as_u64().unwrap();

        let estado = p.estado(dueno).await;
        let suya = &estado["cuentas"][0];
        assert_eq!(suya["fallos_seguidos"], 0);
        assert!(suya["pendientes_en"].is_string() && suya["cambios_en"].is_string());
        assert_eq!(
            p.cuenta(dueno, *cuenta).await["prueba"]["ok"],
            true,
            "el asistente probó el token"
        );
    }

    assert!(esperas > 0, "con tres a la vez, el límite las hizo esperar");

    // DIN-03 · Quedaron pedidos que necesitan el pedido completo: el planificador programa el detalle de cada cuenta.
    // Usa solo lo que sobra del límite y deja 10 libres: con 2 por ventana, no pide nada.
    assert_eq!(worker.vuelta(3).await, 3, "el detalle de cada cuenta");
    for (dueno, _, cuenta) in &empresas {
        let vuelta = &p.ejecuciones(dueno, *cuenta).await[0];
        assert_eq!(vuelta["estrategias"], json!(["detalle"]));
        assert_eq!(
            (&vuelta["estado"], &vuelta["peticiones"]),
            (&json!("exitosa"), &json!(0))
        );
    }

    // Con todo al día, el planificador no encola nada hasta que pasa el intervalo (2 min para nuevos).
    assert_eq!(worker.sincronizacion.planificar().await.unwrap(), 0);
    p.reloj.avanzar(2);
    assert_eq!(worker.sincronizacion.planificar().await.unwrap(), 3);
    p.terminar().await;
}

#[tokio::test]
async fn con_paginacion_inestable_el_historial_no_pierde_pedidos() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Inestable", "dueno").await;
    let token = "sim-inestable-tienda-0001";
    let ayer = HOY.yesterday().unwrap();
    let cuenta = p.conectar(&dueno, "Tienda", token, Some("2026-12-01")).await;
    assert_eq!(p.completa_desde(cuenta).await, HOY, "desde que se conecta");

    worker.vuelta(1).await;

    // 230 por día, de a 6 en el mismo segundo y en otro orden en cada página: el solapamiento los cubre.
    let guardados = p.guardados(dueno.empresa.unwrap()).await;
    for dia in [date(2026, 12, 1), ayer, HOY] {
        let del_dia = p.en_dropi(token, dia, dia);
        let faltan = del_dia.difference(&guardados).count();
        assert_eq!(faltan, 0, "faltan {faltan} pedidos del {dia}");
    }
    let datos = p.cuenta(&dueno, cuenta).await;
    assert!(datos["historial_completo_en"].is_string(), "{datos}");
    // LOG-05 · Están todos desde donde llegó el historial, también mientras se recarga.
    assert_eq!(p.completa_desde(cuenta).await, date(2026, 12, 1));
    let recargar = json!({ "tipo": "historial", "cuenta": cuenta });
    let r =
        p.e.pedir(
            Method::POST,
            "/api/v1/dropi/sincronizaciones",
            Some(recargar),
            Some(&dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::ACCEPTED, "{:?}", r.cuerpo);
    assert_eq!(p.completa_desde(cuenta).await, date(2026, 12, 1));
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(
        vuelta["estrategias"],
        json!(["pendientes", "nuevos", "cambios", "historial"])
    );
    assert_eq!(vuelta["estado"], "exitosa");
    p.terminar().await;
}

#[tokio::test]
async fn el_token_nunca_sale_y_solo_lo_descifra_su_cuenta() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let a = p.e.empresa_con_propietario("Empresa A", "duena").await;
    let b = p.e.empresa_con_propietario("Empresa B", "duenb").await;
    let token_a = "sim-secreto-empresa-a-7f3c";
    let token_b = "sim-secreto-empresa-b-91de";
    let cuenta_a = p.conectar(&a, "Tienda A", token_a, None).await;
    let cuenta_b = p.conectar(&b, "Tienda B", token_b, None).await;

    // Ni en la API, ni en la auditoría, ni en claro en la base.
    let r =
        p.e.pedir(Method::GET, "/api/v1/dropi/cuentas", None, Some(&a))
            .await;
    assert!(!r.cuerpo.to_string().contains(token_a));
    assert_eq!(r.cuerpo[0]["token_final"], "7f3c");
    let auditoria: Vec<String> =
        sqlx::query_scalar("SELECT concat(antes::text, despues::text) FROM auditoria.registro")
            .fetch_all(&p.e.base.propietario)
            .await
            .unwrap();
    assert!(
        !auditoria.is_empty()
            && auditoria
                .iter()
                .all(|x| !x.contains(token_a) && !x.contains(token_b))
    );
    let cifrados: Vec<Vec<u8>> = sqlx::query_scalar("SELECT token_cifrado FROM dropi.cuenta")
        .fetch_all(&p.e.base.propietario)
        .await
        .unwrap();
    assert!(
        cifrados
            .iter()
            .all(|c| !c.windows(token_a.len()).any(|w| w == token_a.as_bytes()))
    );

    // El token cifrado de A, copiado a la cuenta de B, no se descifra: está atado a su empresa y su cuenta.
    sqlx::query("UPDATE dropi.cuenta SET token_cifrado = (SELECT token_cifrado FROM dropi.cuenta WHERE id = $1) WHERE id = $2")
        .bind(cuenta_a)
        .bind(cuenta_b)
        .execute(&p.e.base.propietario)
        .await
        .unwrap();
    worker.vuelta(2).await;
    let vuelta_b = &p.ejecuciones(&b, cuenta_b).await[0];
    assert_eq!(vuelta_b["estado"], "fallida");
    assert!(
        vuelta_b["error"]
            .as_str()
            .unwrap()
            .contains("No se pudo leer el token guardado"),
        "{vuelta_b}"
    );
    assert_eq!(vuelta_b["peticiones"], 0);
    assert_eq!(p.ejecuciones(&a, cuenta_a).await[0]["estado"], "exitosa");
    assert!(
        p.guardados(b.empresa.unwrap()).await.is_empty(),
        "B no recibió pedidos de A"
    );
    // Solo llegaron peticiones con el token de A desde su cuenta: la prueba del asistente y su vuelta.
    let vuelta_a = &p.ejecuciones(&a, cuenta_a).await[0];
    assert_eq!(
        p.simulador.peticiones(token_a).len(),
        vuelta_a["peticiones"].as_u64().unwrap() as usize + 1
    );
    p.terminar().await;
}

#[tokio::test]
async fn el_asistente_prueba_el_token_y_un_token_rechazado_detiene_la_cuenta() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Vencida", "dueno").await;
    let cuenta = p
        .conectar(&dueno, "Tienda", "sim-vencido-tienda-0001", None)
        .await;

    // El asistente: la prueba corre en el worker y deja su resultado en la cuenta.
    worker.atender(1).await;
    let datos = p.cuenta(&dueno, cuenta).await;
    assert_eq!(datos["prueba"]["ok"], false, "{datos}");
    assert!(datos["prueba"]["detalle"].as_str().unwrap().contains("401"));
    assert!(datos["token_rechazado_en"].is_string());
    assert_eq!(
        worker.sincronizacion.planificar().await.unwrap(),
        0,
        "sin token válido no sincroniza"
    );
    let r =
        p.e.pedir(
            Method::POST,
            "/api/v1/dropi/sincronizaciones",
            Some(json!({ "tipo": "rapida", "cuenta": cuenta })),
            Some(&dueno),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "cuenta_detenida"),
        "{:?}",
        r.cuerpo
    );

    // Con un token nuevo se vuelve a probar y sincroniza.
    let edicion = json!({
        "version": datos["version"], "nombre": "Tienda", "token": "sim-tienda-renovada-0001", "activa": true,
        "historial_desde": null, "configuracion": datos["configuracion"],
    });
    let ruta = format!("/api/v1/dropi/cuentas/{cuenta}");
    let r = p.e.pedir(Method::PUT, &ruta, Some(edicion), Some(&dueno)).await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert!(r.cuerpo["token_rechazado_en"].is_null());
    worker.vuelta(1).await;
    let datos = p.cuenta(&dueno, cuenta).await;
    assert_eq!(datos["prueba"]["ok"], true, "{datos}");
    assert_eq!(p.ejecuciones(&dueno, cuenta).await[0]["estado"], "exitosa");
    assert!(!p.guardados(dueno.empresa.unwrap()).await.is_empty());

    // Si Dropi rechaza el token en plena vuelta, la cuenta se detiene y avisa a los administradores.
    let vencido = json!({
        "version": datos["version"], "nombre": "Tienda", "token": "sim-vencido-otra-vez-0002", "activa": true,
        "historial_desde": null, "configuracion": datos["configuracion"],
    });
    let r = p.e.pedir(Method::PUT, &ruta, Some(vencido), Some(&dueno)).await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    // Sin la prueba del asistente: que lo descubra la vuelta.
    sqlx::query("DELETE FROM trabajos.trabajo WHERE tipo = 'dropi.probar_cuenta'")
        .execute(&p.e.base.propietario)
        .await
        .unwrap();
    p.reloj.avanzar(5);
    assert_eq!(worker.vuelta(1).await, 1);
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(vuelta["estado"], "fallida");
    assert_eq!(vuelta["peticiones"], 1, "un 401 no se reintenta");
    let datos = p.cuenta(&dueno, cuenta).await;
    assert!(datos["token_rechazado_en"].is_string(), "{datos}");
    assert_eq!(
        datos["fallos_seguidos"], 0,
        "no es una falla que pause: espera un token nuevo"
    );
    let avisos = p.avisos(&dueno).await;
    assert!(
        avisos
            .iter()
            .any(|(t, e)| t.contains("rechazó el token") && e.as_deref() == Some("/app/dropi")),
        "{avisos:?}"
    );
    p.reloj.avanzar(30);
    assert_eq!(worker.sincronizacion.planificar().await.unwrap(), 0);
    p.terminar().await;
}

#[tokio::test]
async fn cinco_vueltas_fallidas_seguidas_pausan_la_cuenta_15_minutos_y_avisan() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Caida", "dueno").await;
    let otra = p.e.empresa_con_propietario("Sana", "duena").await;
    // Dropi responde 500 siempre a este token.
    let cuenta = p.conectar(&dueno, "Tienda", "sim-falla-tienda-0001", None).await;
    p.conectar(&otra, "Tienda", "sim-sana-tienda-0001", None).await;

    for vuelta in 1..=5 {
        assert_eq!(worker.vuelta(2).await, 2, "vuelta {vuelta}");
        let datos = p.cuenta(&dueno, cuenta).await;
        if vuelta < 5 {
            assert_eq!(datos["fallos_seguidos"], vuelta, "{datos}");
            assert!(datos["pausada_hasta"].is_null());
        }
        // La otra cuenta sigue como si nada.
        p.reloj.avanzar(2);
    }
    let datos = p.cuenta(&dueno, cuenta).await;
    let pausada_hasta: Timestamp = datos["pausada_hasta"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        pausada_hasta,
        hora_de_colombia(HOY, 10, 8).checked_add(15.minutes()).unwrap()
    );
    assert_eq!(datos["fallos_seguidos"], 0, "al reanudar cuenta de cero");
    assert!(datos["ultimo_error"].as_str().unwrap().contains("500"), "{datos}");
    let ejecuciones = p.ejecuciones(&dueno, cuenta).await;
    assert_eq!(ejecuciones.len(), 5);
    assert!(ejecuciones.iter().all(|x| x["estado"] == "fallida"));
    // Cada vuelta: la petición y sus 2 reintentos.
    assert!(ejecuciones.iter().all(|x| x["peticiones"] == 3));
    let avisos = p.avisos(&dueno).await;
    assert_eq!(
        avisos
            .iter()
            .filter(|(t, e)| t.contains("se pausó 15 minutos") && e.as_deref() == Some("/app/dropi"))
            .count(),
        1,
        "{avisos:?}"
    );
    let de_la_otra = p.avisos(&otra).await;
    assert!(
        de_la_otra.iter().all(|(t, _)| !t.contains("se pausó")),
        "el aviso es solo para su empresa"
    );
    assert!(
        de_la_otra.iter().any(|(t, _)| t.contains("estados nuevos")),
        "la otra avisa lo suyo: {de_la_otra:?}"
    );
    // Las fallas de Dropi quedan en la cuenta: los trabajos terminan bien y la cola no los reintenta.
    let sin_terminar: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM trabajos.trabajo WHERE tipo = 'dropi.sincronizar' AND estado <> 'completado'",
    )
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(sin_terminar, 0);

    // En pausa no se planifica ni se puede pedir; pasada la pausa, sigue sola.
    assert_eq!(worker.vuelta(2).await, 1, "solo la otra cuenta");
    let r =
        p.e.pedir(
            Method::POST,
            "/api/v1/dropi/sincronizaciones",
            Some(json!({ "tipo": "rapida", "cuenta": cuenta })),
            Some(&dueno),
        )
        .await;
    assert_eq!(r.codigo(), "cuenta_detenida", "{:?}", r.cuerpo);
    p.reloj.avanzar(15);
    assert_eq!(worker.sincronizacion.planificar().await.unwrap(), 2);
    p.terminar().await;
}

#[tokio::test]
async fn la_conciliacion_trae_lo_que_falta_retira_lo_borrado_y_deja_el_resultado_por_dia() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Conciliada", "dueno").await;
    let empresa = dueno.empresa.unwrap();
    let token = "sim-conciliada-tienda-0001";
    let ayer = HOY.yesterday().unwrap();
    let cuenta = p.conectar(&dueno, "Tienda", token, Some(&ayer.to_string())).await;
    worker.vuelta(1).await;
    let antes = p.guardados(empresa).await;
    let de_ayer = p.en_dropi(token, ayer, ayer);
    assert!(de_ayer.is_subset(&antes), "el historial trajo ayer");

    // Dropi borra un pedido de ayer; la conciliación de los 7 días anteriores lo retira y trae los que faltan.
    let borrado = *de_ayer.iter().min().unwrap();
    p.simulador.borrar(token, borrado);
    let r =
        p.e.pedir(
            Method::POST,
            "/api/v1/dropi/sincronizaciones",
            Some(json!({ "tipo": "conciliacion" })),
            Some(&dueno),
        )
        .await;
    assert_eq!(
        (r.estado, &r.cuerpo),
        (StatusCode::ACCEPTED, &json!({ "cuentas": 1 }))
    );
    assert_eq!(p.estado(&dueno).await["cuentas"][0]["conciliacion_pendiente"], 7);
    worker.atender(1).await;

    let despues = p.guardados(empresa).await;
    assert!(!despues.contains(&borrado), "se retiró el borrado");
    let semana = p.en_dropi(token, HOY.checked_sub(7.days()).unwrap(), ayer);
    assert!(semana.is_subset(&despues), "trajo los 7 días");
    let estado = p.estado(&dueno).await;
    assert_eq!(estado["cuentas"][0]["conciliacion_pendiente"], 0);
    assert!(estado["cuentas"][0]["conciliacion_en"].is_string());
    let conciliaciones = estado["conciliaciones"].as_array().unwrap();
    assert_eq!(conciliaciones.len(), 7);
    let de_ayer_k = conciliaciones
        .iter()
        .find(|k| k["dia"] == ayer.to_string())
        .unwrap();
    assert_eq!(
        de_ayer_k["en_dropi"].as_u64().unwrap() as usize,
        de_ayer.len() - 1
    );
    assert_eq!(de_ayer_k["guardados"].as_u64().unwrap() as usize, de_ayer.len());
    assert_eq!(
        (&de_ayer_k["nuevos"], &de_ayer_k["retirados"]),
        (&json!(0), &json!(1))
    );
    let hace_una_semana = HOY.checked_sub(7.days()).unwrap();
    let viejo = conciliaciones
        .iter()
        .find(|k| k["dia"] == hace_una_semana.to_string())
        .unwrap();
    let en_dropi = viejo["en_dropi"].as_u64().unwrap();
    assert_eq!(
        en_dropi as usize,
        p.en_dropi(token, hace_una_semana, hace_una_semana).len()
    );
    assert_eq!(
        viejo["guardados"].as_u64().unwrap() + viejo["nuevos"].as_u64().unwrap(),
        en_dropi,
        "lo que faltaba llegó"
    );
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(
        (&vuelta["solicitada"], &vuelta["estado"]),
        (&json!(true), &json!("exitosa"))
    );
    assert_eq!(vuelta["pedidos_retirados"], 1);
    p.terminar().await;
}

#[tokio::test]
async fn actualizar_un_pedido_lo_trae_solo_a_el_en_la_siguiente_vuelta() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Refresco", "dueno").await;
    let cuenta = p
        .conectar(&dueno, "Tienda", "sim-refresco-tienda-0001", None)
        .await;
    worker.vuelta(1).await;
    let (pedido, id_externo): (i64, i64) =
        sqlx::query_as("SELECT id, id_externo FROM pedidos.pedido WHERE empresa_id = $1 ORDER BY id LIMIT 1")
            .bind(dueno.empresa.unwrap())
            .fetch_one(&p.e.base.propietario)
            .await
            .unwrap();
    let antes = p.simulador.peticiones("sim-refresco-tienda-0001").len();

    let ruta = format!("/api/v1/pedidos/{pedido}/refresco");
    let r = p.e.pedir(Method::POST, &ruta, None, Some(&dueno)).await;
    assert_eq!(r.estado, StatusCode::ACCEPTED, "{:?}", r.cuerpo);
    // Sin que le toque nada más (el reloj no avanzó): la vuelta trae solo ese pedido, con una petición.
    worker.atender(1).await;
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(vuelta["estrategias"], json!(["pedidos"]));
    assert_eq!(
        (&vuelta["solicitada"], &vuelta["pedidos_recibidos"]),
        (&json!(true), &json!(1))
    );
    assert_eq!(
        p.simulador.peticiones("sim-refresco-tienda-0001").len(),
        antes + 1
    );
    let pendientes: i64 = sqlx::query_scalar("SELECT count(*) FROM dropi.refresco")
        .fetch_one(&p.e.base.propietario)
        .await
        .unwrap();
    assert_eq!(pendientes, 0);

    // Si Dropi ya no lo tiene, la vuelta no falla: el pedido sale de la lista y se retira.
    p.simulador.borrar("sim-refresco-tienda-0001", id_externo);
    let r = p.e.pedir(Method::POST, &ruta, None, Some(&dueno)).await;
    assert_eq!(r.estado, StatusCode::ACCEPTED);
    worker.atender(1).await;
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(
        (
            &vuelta["estado"],
            &vuelta["pedidos_recibidos"],
            &vuelta["pedidos_retirados"]
        ),
        (&json!("exitosa"), &json!(0), &json!(1))
    );
    assert!(!p.guardados(dueno.empresa.unwrap()).await.contains(&id_externo));
    assert_eq!(p.por_verificar().await, 0);
    p.terminar().await;
}

/// Lo que hace Dropi al cambiarle la transportadora a un pedido: crea otro y borra el viejo, aunque sea de
/// otro día. Ni los nuevos (solo hoy) ni los cambios (el viejo ya no existe) se enteran.
#[tokio::test]
async fn un_pendiente_que_dropi_borra_sale_de_pendientes_aunque_no_sea_de_hoy() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Transportadora", "dueno").await;
    let empresa = dueno.empresa.unwrap();
    let token = "sim-transportadora-tienda-0001";
    let antier = HOY.checked_sub(2.days()).unwrap();
    let cuenta = p
        .conectar(&dueno, "Tienda", token, Some(&antier.to_string()))
        .await;
    p.sin_detalle(cuenta).await;
    worker.vuelta(1).await;
    // Dos pedidos de antier que siguen pendientes en Dropi.
    let de_antier = p.simulador.pedidos_del_dia(token, antier);
    let (borrado, queda) = (de_antier[0], de_antier[1]);
    for id in [borrado, queda] {
        assert!(p.simulador.cambiar_estado(token, id, "PENDIENTE CONFIRMACION"));
    }
    p.reloj.avanzar(5);
    worker.vuelta(1).await;
    assert_eq!(
        p.estado_de(empresa, borrado).await.as_deref(),
        Some("PENDIENTE CONFIRMACION")
    );
    // Lo que dejó de estar pendiente y trajeron los cambios de la misma vuelta no se pregunta.
    assert_eq!(p.por_verificar().await, 0);

    // Se borra uno: la lista de pendientes ya no lo trae y en la vuelta siguiente se pregunta por él.
    p.simulador.borrar(token, borrado);
    p.reloj.avanzar(2);
    worker.vuelta(1).await;
    assert_eq!(
        p.ejecuciones(&dueno, cuenta).await[0]["estrategias"],
        json!(["pendientes", "nuevos"])
    );
    assert_eq!(p.por_verificar().await, 1);
    let antes = p.simulador.peticiones(token).len();
    worker.vuelta(1).await;
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(vuelta["estrategias"], json!(["pedidos"]));
    assert_eq!(
        (&vuelta["solicitada"], &vuelta["pedidos_retirados"]),
        (&json!(false), &json!(1))
    );
    assert_eq!(
        p.simulador.peticiones(token).len(),
        antes + 1,
        "una sola petición"
    );
    let guardados = p.guardados(empresa).await;
    assert!(!guardados.contains(&borrado), "se retiró");
    assert!(guardados.contains(&queda));
    assert_eq!(
        p.estado_de(empresa, queda).await.as_deref(),
        Some("PENDIENTE CONFIRMACION")
    );
    assert_eq!(p.por_verificar().await, 0);
    p.terminar().await;
}

/// Si se cambia la transportadora a muchos pedidos de un día, Dropi trae menos del 70 % de lo guardado y la
/// regla no deja retirar los viejos: se le pregunta por cada uno.
#[tokio::test]
async fn los_ausentes_que_la_regla_del_70_por_ciento_no_deja_retirar_se_preguntan_uno_por_uno() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Muchos borrados", "dueno").await;
    let empresa = dueno.empresa.unwrap();
    let token = "sim-borrados-tienda-0001";
    let ayer = HOY.yesterday().unwrap();
    let cuenta = p.conectar(&dueno, "Tienda", token, Some(&ayer.to_string())).await;
    p.sin_detalle(cuenta).await;
    worker.vuelta(1).await;
    let de_ayer = p.simulador.pedidos_del_dia(token, ayer);
    assert!(
        p.guardados(empresa)
            .await
            .is_superset(&de_ayer.iter().copied().collect())
    );
    // Se borra la mitad (un día tiene de 8 a 32: caben en una vuelta).
    let borrados: Vec<i64> = de_ayer.iter().copied().step_by(2).collect();
    for id in &borrados {
        p.simulador.borrar(token, *id);
    }

    let r =
        p.e.pedir(
            Method::POST,
            "/api/v1/dropi/sincronizaciones",
            Some(json!({ "tipo": "conciliacion" })),
            Some(&dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::ACCEPTED, "{:?}", r.cuerpo);
    worker.atender(1).await;
    let k = p.estado(&dueno).await["conciliaciones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["dia"] == ayer.to_string())
        .cloned()
        .unwrap();
    assert_eq!(
        k["retirados"], 0,
        "por la lista no se retira: llegó menos del 70 %"
    );
    assert_eq!(p.por_verificar().await, borrados.len() as i64);

    worker.vuelta(1).await;
    let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
    assert_eq!(vuelta["estrategias"], json!(["pedidos"]));
    assert_eq!(vuelta["pedidos_retirados"], json!(borrados.len()));
    let guardados = p.guardados(empresa).await;
    assert!(borrados.iter().all(|id| !guardados.contains(id)));
    assert!(de_ayer.iter().skip(1).step_by(2).all(|id| guardados.contains(id)));
    assert_eq!(p.por_verificar().await, 0);
    p.terminar().await;
}

#[tokio::test]
async fn un_worker_recien_arrancado_espera_la_ventana_de_la_cuenta() {
    let p = preparar().await;
    let dueno = p.e.empresa_con_propietario("Arranque", "dueno").await;
    let token = "sim-arranque-tienda-0001";
    p.conectar(&dueno, "Tienda", token, None).await;
    p.worker(holgados(), sin_corte()).vuelta(1).await;
    let ultima = *p.simulador.peticiones(token).last().unwrap();

    // Otro proceso (limitador vacío): la cuenta pidió hace menos de una ventana, así que espera a que pase.
    p.reloj.avanzar(5);
    let reiniciado = p.worker(holgados(), sin_corte());
    assert_eq!(reiniciado.vuelta(1).await, 1);
    let primera = p
        .simulador
        .peticiones(token)
        .into_iter()
        .find(|t| *t > ultima)
        .unwrap();
    assert!(
        primera.duration_since(ultima) >= VENTANA - HOLGURA,
        "{:?}",
        primera.duration_since(ultima)
    );
    p.terminar().await;
}

#[tokio::test]
async fn una_cuenta_de_guatemala_guarda_quetzales_con_centavos_su_hora_y_celulares_con_502() {
    let p = preparar().await;
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Dos países", "dueno").await;
    let token = "sim-gt-tienda-0001";
    let cuerpo =
        json!({ "nombre": "Guatemala", "pais": "GT", "token": token, "historial_desde": "2026-12-02" });
    let r =
        p.e.pedir(Method::POST, "/api/v1/dropi/cuentas", Some(cuerpo), Some(&dueno))
            .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);

    worker.vuelta(1).await;

    let guardados: Vec<(i64, String, i64, i64, Option<String>, i64)> = sqlx::query_as(
        "SELECT p.id_externo, p.moneda, p.total, p.flete, c.telefono::text, \
                extract(epoch FROM p.creado_en_origen)::bigint \
         FROM pedidos.pedido p LEFT JOIN clientes.cliente c ON c.id = p.cliente_id \
         WHERE p.empresa_id = $1",
    )
    .bind(dueno.empresa.unwrap())
    .fetch_all(&p.e.base.propietario)
    .await
    .unwrap();
    // Llegan los del historial pedido (y los pendientes de antes, que también se traen).
    let ids: HashSet<i64> = guardados.iter().map(|g| g.0).collect();
    let en_dropi = p.en_dropi(token, date(2026, 12, 2), HOY);
    assert!(!en_dropi.is_empty() && en_dropi.is_subset(&ids));
    let guatemala = jiff::tz::TimeZone::get("America/Guatemala").unwrap();
    let mut con_centavos = 0;
    for (id, moneda, total, flete, telefono, creado) in guardados {
        let original = p.simulador.pedido(token, id).unwrap();
        assert_eq!(moneda, "GTQ");
        // Los quetzales se guardan en centavos: «229» son 22900 y un flete de 31,47 son 3147.
        assert_eq!(
            total,
            original["total_order"].as_i64().unwrap() * 100,
            "{original}"
        );
        let flete_original = original["shipping_amount"].as_f64().unwrap();
        assert_eq!(flete, (flete_original * 100.0).round() as i64, "{original}");
        if flete % 100 != 0 {
            con_centavos += 1;
        }
        // El cliente se reconoce por el celular con el prefijo de Guatemala, y la hora de Dropi se lee en la
        // hora de Guatemala.
        assert_eq!(
            telefono,
            Some(format!("502{}", original["phone"].as_str().unwrap())),
            "{original}"
        );
        let escrita: jiff::civil::DateTime = original["created_at"].as_str().unwrap().parse().unwrap();
        assert_eq!(
            creado,
            guatemala.to_timestamp(escrita).unwrap().as_second(),
            "{original}"
        );
    }
    assert!(con_centavos > 0, "ningún flete con centavos");
    p.terminar().await;
}

/// DIN-03 · El dinero de un pedido como quedó guardado: su ganancia exacta (si ya llegó el detalle), su grupo cuando se
/// pidió, si su costo es el del día del pedido y la ganancia que usan los reportes.
async fn dinero(
    p: &Prueba,
    empresa: i64,
    id_externo: i64,
) -> (Option<i64>, Option<String>, bool, Option<i64>) {
    sqlx::query_as(
        "SELECT d.ganancia, d.detalle_grupo::text, bool_and(l.costo_del_pedido), v.ganancia \
         FROM pedidos.pedido p \
         JOIN pedidos.linea l ON l.pedido_id = p.id \
         JOIN pedidos.v_dinero v ON v.pedido_id = p.id \
         LEFT JOIN pedidos.dinero d ON d.pedido_id = p.id \
         WHERE p.empresa_id = $1 AND p.id_externo = $2 \
         GROUP BY d.ganancia, d.detalle_grupo, v.ganancia",
    )
    .bind(empresa)
    .bind(id_externo)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap()
}

/// Lo que manda el simulador en el pedido completo, en pesos (sin decimales).
fn ganancia_en_dropi(p: &Prueba, token: &str, id: i64) -> i64 {
    let completo = p.simulador.pedido_completo(token, id).unwrap();
    completo["dropshipper_amount_to_win"].as_f64().unwrap().round() as i64
}

#[tokio::test]
async fn el_detalle_trae_la_ganancia_exacta_con_lo_que_sobra_del_limite_y_otra_vez_al_terminar() {
    let p = preparar().await;
    // 30 por cuenta en cada ventana, como en producción: el detalle deja 10 libres.
    let worker = p.worker(holgados(), sin_corte());
    let dueno = p.e.empresa_con_propietario("Dinero", "dueno").await;
    let empresa = dueno.empresa.unwrap();
    let token = "sim-dinero-tienda-0001";
    let cuenta = p.conectar(&dueno, "Tienda", token, Some("2026-11-26")).await;
    worker.vuelta(1).await;

    // DIN-01 · De las listas: el costo de hoy en cada línea (sin marcar como del pedido) y si va con recaudo.
    let (lineas, con_costo, del_pedido, con_recaudo): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(l.costo), count(*) FILTER (WHERE l.costo_del_pedido), \
                count(DISTINCT p.id) FILTER (WHERE p.con_recaudo IS NOT NULL) \
         FROM pedidos.linea l JOIN pedidos.pedido p ON p.id = l.pedido_id WHERE p.empresa_id = $1",
    )
    .bind(empresa)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    assert!(lineas > 50, "{lineas}");
    assert_eq!((con_costo, del_pedido), (lineas, 0));
    assert_eq!(
        con_recaudo,
        i64::try_from(p.guardados(empresa).await.len()).unwrap()
    );

    // Los que avanzaron necesitan el detalle; los pendientes y los cancelados, no.
    let necesitan: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pedidos.pedido WHERE empresa_id = $1 AND retirado_en IS NULL \
         AND grupo NOT IN ('pendiente_confirmacion', 'cancelado')",
    )
    .bind(empresa)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    assert!(
        necesitan > 20,
        "la prueba necesita más de una vuelta de detalle: {necesitan}"
    );
    assert_eq!(p.cuenta(&dueno, cuenta).await["detalles_pendientes"], necesitan);

    // Uno que Dropi ya no tiene (lo borró): al pedirlo completo, se retira, como en los refrescos.
    let (borrado,): (i64,) = sqlx::query_as(
        "SELECT id_externo FROM pedidos.pedido WHERE empresa_id = $1 AND grupo = 'entregado' ORDER BY id LIMIT 1",
    )
    .bind(empresa)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    p.simulador.borrar(token, borrado);

    // Cada 2 minutos, una vuelta de detalle hasta que no quede ninguno. Entre vuelta y vuelta pasa la ventana del
    // límite (como pasan los 2 minutos en producción): el detalle solo usa lo que sobra en ella.
    let mut oyente = sqlx::postgres::PgListener::connect_with(&p.e.base.app)
        .await
        .unwrap();
    oyente.listen("notiasis_eventos").await.unwrap();
    let mut vueltas = 0;
    while p.cuenta(&dueno, cuenta).await["detalles_pendientes"] != 0 {
        vueltas += 1;
        assert!(vueltas <= 10, "el detalle no termina");
        tokio::time::sleep(VENTANA).await;
        p.reloj.avanzar(2);
        let antes = p.simulador.peticiones(token).len();
        worker.vuelta(1).await;
        let vuelta = &p.ejecuciones(&dueno, cuenta).await[0];
        assert_eq!(vuelta["estado"], "exitosa", "{vuelta}");
        assert_eq!(
            vuelta["estrategias"].as_array().unwrap().last().unwrap(),
            "detalle",
            "el detalle va al final"
        );
        // NOT-04 · Las pantallas se enteran de las ganancias exactas aunque ningún pedido haya cambiado: con un aviso
        // por vuelta y no con uno por cada pedido completo.
        let mut avisos = 0;
        while let Ok(aviso) = tokio::time::timeout(Duration::from_millis(100), oyente.recv()).await {
            let evento: Value = serde_json::from_str(aviso.unwrap().payload()).unwrap();
            avisos += u32::from(evento["tema"] == "pedidos" && evento["empresa"] == empresa);
        }
        assert!(
            (1..=5).contains(&avisos),
            "{avisos} avisos en la vuelta {vueltas}"
        );
        // Nunca más de 20 por vuelta, además de lo demás que toque.
        assert!(p.simulador.peticiones(token).len() - antes <= 20 + 5, "{vuelta}");
    }
    // Suelta su conexión: `terminar` espera a que no quede ninguna.
    drop(oyente);
    assert!(vueltas >= 2, "{vueltas}");
    // El límite nunca se pasó: 30 por ventana.
    assert!(maximo_en_ventana(&p.simulador.peticiones(token)) <= 30);
    // NOV-01 · Los pedidos completos dejaron sus novedades exactas (las que se vieron en las listas las reemplazó el
    // historial), con el texto de cada una y las que se solucionaron en Dropi.
    let (del_historial, vistas, solucionadas, con_texto): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE n.del_historial), count(*) FILTER (WHERE NOT n.del_historial), \
                count(n.solucionada_en), count(n.texto) \
         FROM pedidos.novedad n JOIN pedidos.pedido p ON p.id = n.pedido_id \
         WHERE p.empresa_id = $1 AND p.retirado_en IS NULL",
    )
    .bind(empresa)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    assert!(
        del_historial > 0 && solucionadas > 0,
        "{del_historial} {solucionadas}"
    );
    assert_eq!((vistas, con_texto), (0, del_historial));
    // LOG-02 · Y sus momentos: se sabe cuándo salió y cuándo se entregó cada entregado, aunque llegara ya entregado.
    let (entregados, medidos): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE m.entregado_en > m.despachado_en AND m.despachado_en >= m.confirmado_en) \
         FROM pedidos.v_momentos m JOIN pedidos.pedido p ON p.id = m.pedido_id \
         WHERE p.empresa_id = $1 AND p.grupo = 'entregado'",
    )
    .bind(empresa)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    assert!(entregados > 0);
    assert_eq!(medidos, entregados);

    // DIN-02 y DIN-03 · La exacta es la de Dropi; el costo, el del día del pedido; y es la que usan los reportes.
    let entregados: Vec<i64> = sqlx::query_scalar(
        "SELECT id_externo FROM pedidos.pedido WHERE empresa_id = $1 AND grupo = 'entregado' AND id_externo <> $2",
    )
    .bind(empresa)
    .bind(borrado)
    .fetch_all(&p.e.base.propietario)
    .await
    .unwrap();
    assert!(!entregados.is_empty());
    for id in &entregados {
        let (exacta, grupo, costo_del_pedido, usada) = dinero(&p, empresa, *id).await;
        let en_dropi = ganancia_en_dropi(&p, token, *id);
        assert_eq!(exacta, Some(en_dropi), "pedido {id}");
        assert_eq!(grupo.as_deref(), Some("entregado"));
        assert!(costo_del_pedido);
        assert_eq!(usada, Some(en_dropi));
    }
    let retirado: bool = sqlx::query_scalar(
        "SELECT retirado_en IS NOT NULL FROM pedidos.pedido WHERE empresa_id = $1 AND id_externo = $2",
    )
    .bind(empresa)
    .bind(borrado)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    assert!(retirado, "Dropi dijo que no existe: se retiró");
    let ejecuciones = p.ejecuciones(&dueno, cuenta).await;
    assert!(
        ejecuciones
            .iter()
            .any(|v| v["pedidos_retirados"].as_u64().unwrap_or(0) > 0),
        "la vuelta lo cuenta como retirado"
    );

    // Un pedido en curso que termina: se vuelve a pedir, con su grupo nuevo.
    let (en_curso,): (i64,) = sqlx::query_as(
        "SELECT id_externo FROM pedidos.pedido WHERE empresa_id = $1 \
         AND grupo IN ('por_despachar', 'en_camino') ORDER BY id LIMIT 1",
    )
    .bind(empresa)
    .fetch_one(&p.e.base.propietario)
    .await
    .unwrap();
    let antes = dinero(&p, empresa, en_curso).await;
    assert!(
        antes.0.is_some() && antes.1.as_deref() != Some("entregado"),
        "{antes:?}"
    );
    assert!(p.simulador.cambiar_estado(token, en_curso, "ENTREGADO"));
    p.reloj.avanzar(5);
    worker.vuelta(1).await; // los cambios lo traen entregado
    p.reloj.avanzar(2);
    worker.vuelta(1).await;
    let despues = dinero(&p, empresa, en_curso).await;
    assert_eq!(despues.1.as_deref(), Some("entregado"), "{despues:?}");
    assert_eq!(despues.0, Some(ganancia_en_dropi(&p, token, en_curso)));
    assert_eq!(p.cuenta(&dueno, cuenta).await["detalles_pendientes"], 0);
    p.terminar().await;
}
