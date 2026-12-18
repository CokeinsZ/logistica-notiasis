//! Casos de uso con dobles en memoria: quién puede qué, el token cifrado y atado a su cuenta (nunca en la
//! auditoría), las validaciones juntas, la concurrencia, lo que se pide a la sincronización y los trabajos
//! que se adelantan. Lo que resuelve la base y el worker (RLS, la sincronización contra el simulador, el
//! límite) lo prueban `crates/app/tests/dropi.rs` y la matriz de acceso.

use std::net::IpAddr;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use jiff::civil::{Date, date};
use notificaciones::api::NotificacionesEnMemoria;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion};
use trabajos::api::TrabajosEnMemoria;

use super::puertos::*;
use super::*;
use crate::infraestructura::cifrado::Cifrador;

const CLAVE: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
const TOKEN: &str = "token-de-prueba-0123456789-abcd";

// ---------------------------------------------------------------------------------------------------
// Dobles
// ---------------------------------------------------------------------------------------------------

/// Cuentas en memoria, por empresa, y lo que se le pidió al repositorio.
#[derive(Debug)]
struct Memoria {
    cuentas: Mutex<Vec<(IdEmpresa, Cuenta)>>,
    creadas: Mutex<Vec<CuentaNueva>>,
    ediciones: Mutex<Vec<EdicionDeCuenta>>,
    solicitudes: Mutex<Vec<(i64, Solicitud)>>,
    refrescos: Mutex<Vec<(i64, i64, IdUsuario)>>,
    /// (empresa, pedido, cuenta, número en Dropi).
    pedidos: Vec<(IdEmpresa, i64, i64, i64)>,
    /// La restricción única que choca al crear.
    duplicado: Option<&'static str>,
    siguiente_id: AtomicI64,
}

fn cuenta(id: i64, nombre: &str) -> Cuenta {
    Cuenta {
        id,
        fuente: 100 + id,
        nombre: nombre.into(),
        pais: "CO".into(),
        moneda: "COP".into(),
        zona_horaria: "America/Bogota".into(),
        token_final: "abcd".into(),
        token_rechazado_en: None,
        activa: true,
        configuracion: Configuracion::default(),
        historial_desde: Some(date(2026, 1, 1)),
        historial_cursor: None,
        historial_completo_en: None,
        ultimas: Ultimas::default(),
        conciliacion_pendiente: 0,
        detalles_pendientes: 0,
        prueba: None,
        fallos_seguidos: 0,
        pausada_hasta: None,
        ultimo_error: None,
        sincronizando: false,
        version: 1,
        creado_en: momento("2026-11-01T12:00:00Z"),
    }
}

#[async_trait]
impl RepositorioDropi<()> for Memoria {
    async fn paises(&self, _: &mut ()) -> Result<Vec<Pais>, ErrorPersistencia> {
        Ok(vec![Pais {
            codigo: "CO".into(),
            nombre: "Colombia".into(),
            moneda: "COP".into(),
            zona_horaria: "America/Bogota".into(),
        }])
    }

    async fn cuentas(&self, _: &mut (), empresa: IdEmpresa) -> Result<Vec<Cuenta>, ErrorPersistencia> {
        let cuentas = self.cuentas.lock().unwrap();
        Ok(cuentas
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, c)| c.clone())
            .collect())
    }

    async fn cuenta(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Cuenta>, ErrorPersistencia> {
        let cuentas = self.cuentas.lock().unwrap();
        Ok(cuentas
            .iter()
            .find(|(e, c)| *e == empresa && c.id == id)
            .map(|(_, c)| c.clone()))
    }

    async fn nuevo_id(&self, _: &mut ()) -> Result<i64, ErrorPersistencia> {
        Ok(self.siguiente_id.fetch_add(1, Ordering::SeqCst))
    }

    async fn crear(&self, _: &mut (), nueva: &CuentaNueva) -> Result<(), ErrorPersistencia> {
        if let Some(restriccion) = self.duplicado {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: restriccion.into(),
            });
        }
        self.creadas.lock().unwrap().push(nueva.clone());
        let mut creada = cuenta(nueva.id, &nueva.nombre);
        creada.token_final = nueva.token.final_visible.clone();
        creada.historial_desde = nueva.historial_desde;
        creada.configuracion = nueva.configuracion;
        self.cuentas.lock().unwrap().push((nueva.empresa, creada));
        Ok(())
    }

    async fn editar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        edicion: &EdicionDeCuenta,
    ) -> Result<bool, ErrorPersistencia> {
        let mut cuentas = self.cuentas.lock().unwrap();
        let Some((_, c)) = cuentas
            .iter_mut()
            .find(|(e, c)| *e == empresa && c.id == id && c.version == version)
        else {
            return Ok(false);
        };
        c.nombre = edicion.nombre.clone();
        c.activa = edicion.activa;
        c.configuracion = edicion.configuracion;
        c.historial_desde = edicion.historial_desde;
        if let Some(token) = &edicion.token {
            c.token_final = token.final_visible.clone();
            c.token_rechazado_en = None;
        }
        c.pausada_hasta = None;
        c.version += 1;
        self.ediciones.lock().unwrap().push(edicion.clone());
        Ok(true)
    }

    async fn solicitar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        cuenta: i64,
        solicitud: &Solicitud,
    ) -> Result<(), ErrorPersistencia> {
        self.solicitudes.lock().unwrap().push((cuenta, solicitud.clone()));
        Ok(())
    }

    async fn ubicar_pedido(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Option<(i64, i64)>, ErrorPersistencia> {
        Ok(self
            .pedidos
            .iter()
            .find(|(e, p, _, _)| *e == empresa && *p == pedido)
            .map(|(_, _, cuenta, id)| (*cuenta, *id)))
    }

    async fn pedir_refresco(
        &self,
        _: &mut (),
        _: IdEmpresa,
        cuenta: i64,
        id_dropi: i64,
        autor: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        self.refrescos.lock().unwrap().push((cuenta, id_dropi, autor));
        Ok(())
    }

    async fn ejecuciones(
        &self,
        _: &mut (),
        _: IdEmpresa,
        _: Option<i64>,
        _: u32,
    ) -> Result<Vec<Ejecucion>, ErrorPersistencia> {
        Ok(Vec::new())
    }

    async fn conciliaciones(
        &self,
        _: &mut (),
        _: IdEmpresa,
        _: Date,
    ) -> Result<Vec<Conciliacion>, ErrorPersistencia> {
        Ok(Vec::new())
    }
}

struct Entorno {
    casos: CasosDeUso<()>,
    memoria: Arc<Memoria>,
    cifrador: Arc<Cifrador>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
    trabajos: Arc<TrabajosEnMemoria>,
}

fn momento(texto: &str) -> Timestamp {
    texto.parse().unwrap()
}

/// Son las 21:00 del 3 de diciembre en Bogotá (ya el 4 en UTC).
const AHORA: &str = "2026-12-04T02:00:00Z";

/// La empresa 1 tiene las cuentas 1 «Principal» (sincroniza) y 2 «Pausada»; la empresa 2, la 9 «Ajena».
fn entorno_con(duplicado: Option<&'static str>) -> Entorno {
    let empresa = IdEmpresa::nuevo(1);
    let mut pausada = cuenta(2, "Pausada");
    pausada.pausada_hasta = Some(momento("2026-12-04T02:10:00Z"));
    let memoria = Arc::new(Memoria {
        cuentas: Mutex::new(vec![
            (empresa, cuenta(1, "Principal")),
            (empresa, pausada),
            (IdEmpresa::nuevo(2), cuenta(9, "Ajena")),
        ]),
        creadas: Mutex::default(),
        ediciones: Mutex::default(),
        solicitudes: Mutex::default(),
        refrescos: Mutex::default(),
        pedidos: vec![(empresa, 500, 1, 98_874_201), (IdEmpresa::nuevo(2), 900, 9, 77)],
        duplicado,
        siguiente_id: AtomicI64::new(40),
    });
    let cifrador = Arc::new(Cifrador::nuevo(CLAVE, 1, None).unwrap());
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    let trabajos = Arc::new(TrabajosEnMemoria::default());
    let casos = CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        repositorio: memoria.clone(),
        cifrado: cifrador.clone(),
        trabajos: trabajos.clone(),
        auditoria: auditoria.clone(),
        eventos: notificaciones.clone(),
        reloj: Arc::new(RelojFijo(momento(AHORA))),
    };
    Entorno {
        casos,
        memoria,
        cifrador,
        auditoria,
        notificaciones,
        trabajos,
    }
}

fn entorno() -> Entorno {
    entorno_con(None)
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn administrador() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(11),
        Rol::Administrador,
        true,
        [],
    )
}

fn confirmador(permisos: impl IntoIterator<Item = Permiso>) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(20),
        Rol::Confirmador,
        false,
        permisos,
    )
}

fn confirmador_con_todo() -> ActorDeEmpresa {
    confirmador(Permiso::TODOS.iter().copied())
}

fn datos() -> DatosDeCuenta {
    DatosDeCuenta {
        nombre: "  Tienda   nueva ".into(),
        pais: "CO".into(),
        token: format!("  {TOKEN}\n"),
        historial_desde: Some(date(2026, 6, 1)),
        configuracion: Configuracion::default(),
    }
}

fn edicion(token: Option<&str>) -> DatosDeEdicion {
    DatosDeEdicion {
        nombre: "Principal".into(),
        token: token.map(Into::into),
        activa: true,
        historial_desde: Some(date(2026, 1, 1)),
        configuracion: Configuracion {
            nuevos_dia_min: 3,
            ..Configuracion::default()
        },
    }
}

fn campos(error: &ErrorDropi) -> Vec<String> {
    match error {
        ErrorDropi::Datos(errores) => errores.iter().map(|e| e.campo.clone()).collect(),
        otro => panic!("se esperaban errores de datos: {otro:?}"),
    }
}

// ---------------------------------------------------------------------------------------------------
// Cuentas
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn solo_el_administrador_maneja_las_cuentas() {
    let e = entorno();
    let confirmador = confirmador_con_todo();
    assert!(matches!(
        e.casos.paises(&confirmador).await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(matches!(
        e.casos.cuentas(&confirmador).await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(matches!(
        e.casos.crear_cuenta(&confirmador, datos(), ip()).await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(matches!(
        e.casos
            .editar_cuenta(&confirmador, 1, 1, edicion(None), ip())
            .await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(matches!(
        e.casos.probar_cuenta(&confirmador, 1).await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(e.memoria.creadas.lock().unwrap().is_empty());
    assert!(e.trabajos.encolados().is_empty());
}

#[tokio::test]
async fn conectar_guarda_el_token_cifrado_y_atado_a_la_cuenta_y_lo_prueba() {
    let e = entorno();
    let admin = administrador();
    let creada = e.casos.crear_cuenta(&admin, datos(), ip()).await.unwrap();
    assert_eq!(creada.id, 40, "el ID reservado");
    assert_eq!(creada.nombre, "Tienda nueva");
    assert_eq!(creada.token_final, "abcd");

    let nueva = e.memoria.creadas.lock().unwrap()[0].clone();
    assert_eq!((nueva.empresa, nueva.pais.as_str()), (admin.empresa, "CO"));
    assert_eq!(nueva.historial_desde, Some(date(2026, 6, 1)));
    assert!(!String::from_utf8_lossy(&nueva.token.bytes).contains("token-de-prueba"));
    assert_eq!(
        e.cifrador
            .descifrar(&nueva.token.bytes, nueva.token.version, admin.empresa, 40)
            .unwrap(),
        TOKEN,
        "se guarda sin los espacios de los lados"
    );
    assert!(
        e.cifrador
            .descifrar(&nueva.token.bytes, 1, IdEmpresa::nuevo(2), 40)
            .is_err(),
        "no sirve en otra empresa"
    );
    assert!(
        e.cifrador
            .descifrar(&nueva.token.bytes, 1, admin.empresa, 41)
            .is_err(),
        "ni en otra cuenta"
    );

    let entrada = &e.auditoria.entradas()[0];
    assert_eq!(
        (entrada.accion, entrada.entidad, entrada.entidad_id.as_str()),
        ("cuenta.creada", "cuenta_dropi", "40")
    );
    let auditado = entrada.despues.as_ref().unwrap().to_string();
    assert!(auditado.contains("\"token_final\":\"abcd\""));
    assert!(
        !auditado.contains("token-de-prueba"),
        "el token nunca va a la auditoría"
    );

    let trabajos = e.trabajos.encolados();
    assert_eq!(trabajos.len(), 1);
    assert_eq!(trabajos[0].tipo, TRABAJO_PROBAR);
    assert_eq!(trabajos[0].empresa, Some(admin.empresa));
    assert_eq!(trabajos[0].carga["cuenta"], 40);
    assert_eq!(
        trabajos[0].clave_activa.as_deref(),
        Some("dropi.probar_cuenta:40")
    );
    assert_eq!(e.notificaciones.temas(), [TEMA]);
}

#[tokio::test]
async fn conectar_revisa_todos_los_datos_juntos() {
    let e = entorno();
    let malos = DatosDeCuenta {
        nombre: "X".into(),
        pais: "ZZ".into(),
        token: "corto".into(),
        historial_desde: None,
        configuracion: Configuracion {
            nuevos_dia_min: 0,
            ..Configuracion::default()
        },
    };
    let error = e
        .casos
        .crear_cuenta(&administrador(), malos, ip())
        .await
        .unwrap_err();
    assert_eq!(campos(&error), ["nombre", "token", "nuevos_dia_min", "pais"]);

    // El historial no puede empezar después de hoy en Bogotá (todavía es 3 de diciembre allá).
    let mut manana = datos();
    manana.historial_desde = Some(date(2026, 12, 4));
    let error = e
        .casos
        .crear_cuenta(&administrador(), manana, ip())
        .await
        .unwrap_err();
    assert_eq!(campos(&error), ["historial_desde"]);
    let mut hoy = datos();
    hoy.historial_desde = Some(date(2026, 12, 3));
    e.casos.crear_cuenta(&administrador(), hoy, ip()).await.unwrap();
}

#[tokio::test]
async fn un_nombre_repetido_se_explica_aunque_choque_la_fuente() {
    for restriccion in ["cuenta_nombre_uk", "fuente_nombre_uk"] {
        let e = entorno_con(Some(restriccion));
        let error = e
            .casos
            .crear_cuenta(&administrador(), datos(), ip())
            .await
            .unwrap_err();
        assert!(
            matches!(error, ErrorDropi::NombreRepetido),
            "{restriccion}: {error:?}"
        );
        assert!(e.auditoria.entradas().is_empty());
    }
}

#[tokio::test]
async fn editar_sin_token_lo_conserva_y_con_uno_nuevo_lo_vuelve_a_probar() {
    let e = entorno();
    let admin = administrador();
    let editada = e
        .casos
        .editar_cuenta(&admin, 1, 1, edicion(Some("   ")), ip())
        .await
        .unwrap();
    assert_eq!((editada.version, editada.configuracion.nuevos_dia_min), (2, 3));
    assert_eq!(
        e.memoria.ediciones.lock().unwrap()[0].token,
        None,
        "un token vacío no cambia nada"
    );
    assert!(e.trabajos.encolados().is_empty(), "sin token nuevo no hay prueba");
    let entrada = &e.auditoria.entradas()[0];
    assert_eq!(entrada.accion, "cuenta.editada");
    assert_eq!(entrada.antes.as_ref().unwrap()["nuevos_dia_min"], 2);
    assert_eq!(entrada.despues.as_ref().unwrap()["token_cambiado"], false);

    assert!(matches!(
        e.casos.editar_cuenta(&admin, 1, 1, edicion(None), ip()).await,
        Err(ErrorDropi::Cambiado)
    ));

    let nuevo = "otro-token-de-prueba-9876-wxyz";
    let editada = e
        .casos
        .editar_cuenta(&admin, 1, 2, edicion(Some(nuevo)), ip())
        .await
        .unwrap();
    assert_eq!(editada.token_final, "wxyz");
    let token = e.memoria.ediciones.lock().unwrap()[1].token.clone().unwrap();
    assert_eq!(
        e.cifrador
            .descifrar(&token.bytes, token.version, admin.empresa, 1)
            .unwrap(),
        nuevo
    );
    let entrada = &e.auditoria.entradas()[1];
    assert_eq!(entrada.despues.as_ref().unwrap()["token_cambiado"], true);
    assert!(!entrada.despues.as_ref().unwrap().to_string().contains(nuevo));
    assert_eq!(e.trabajos.encolados()[0].tipo, TRABAJO_PROBAR);

    assert!(
        matches!(
            e.casos.editar_cuenta(&admin, 9, 1, edicion(None), ip()).await,
            Err(ErrorDropi::CuentaNoEncontrada)
        ),
        "la de otra empresa no existe"
    );
    let error = e
        .casos
        .editar_cuenta(&admin, 1, 3, edicion(Some("corto")), ip())
        .await
        .unwrap_err();
    assert_eq!(campos(&error), ["token"]);
}

// ---------------------------------------------------------------------------------------------------
// Sincronización
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn traer_de_dropi_lo_pide_quien_ve_o_gestiona_pedidos_y_salta_las_detenidas() {
    for actor in [
        confirmador([Permiso::VerPedidos]),
        confirmador([Permiso::GestionarPedidos]),
    ] {
        let e = entorno();
        assert_eq!(
            e.casos
                .sincronizar(&actor, TipoDeSincronizacion::Rapida, None)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            *e.memoria.solicitudes.lock().unwrap(),
            [(1, Solicitud::Traer(momento(AHORA)))],
            "la pausada no"
        );
        let trabajos = e.trabajos.encolados();
        assert_eq!(trabajos.len(), 1);
        assert_eq!(trabajos[0].tipo, TRABAJO_SINCRONIZAR);
        assert_eq!(trabajos[0].clave_activa.as_deref(), Some("dropi.sincronizar:1"));
        assert_eq!(trabajos[0].prioridad, 10, "lo que pide una persona sale antes");
        assert_eq!(trabajos[0].solicitado_por, Some(actor.usuario));
        assert_eq!(trabajos[0].carga["solicitada"], true);
    }
    let e = entorno();
    let sin_permiso = confirmador([Permiso::VerClientes]);
    assert!(matches!(
        e.casos
            .sincronizar(&sin_permiso, TipoDeSincronizacion::Rapida, None)
            .await,
        Err(ErrorDropi::SinPermiso)
    ));
    for tipo in [
        TipoDeSincronizacion::Conciliacion,
        TipoDeSincronizacion::Historial,
    ] {
        assert!(
            matches!(
                e.casos.sincronizar(&confirmador_con_todo(), tipo, None).await,
                Err(ErrorDropi::SinPermiso)
            ),
            "{tipo:?} es solo de administradores"
        );
    }
}

#[tokio::test]
async fn conciliar_pide_los_7_dias_anteriores_en_la_zona_de_la_cuenta_y_recargar_reinicia_el_historial() {
    let e = entorno();
    let admin = administrador();
    e.casos
        .sincronizar(&admin, TipoDeSincronizacion::Conciliacion, Some(1))
        .await
        .unwrap();
    e.casos
        .sincronizar(&admin, TipoDeSincronizacion::Historial, Some(1))
        .await
        .unwrap();
    let dias: Vec<Date> = (26..=30).rev().map(|d| date(2026, 11, d)).collect();
    let mut esperados = vec![date(2026, 12, 2), date(2026, 12, 1)];
    esperados.extend(dias);
    assert_eq!(
        *e.memoria.solicitudes.lock().unwrap(),
        [
            (1, Solicitud::Conciliar(esperados)),
            (1, Solicitud::RecargarHistorial)
        ],
        "hoy es 3 de diciembre en Bogotá"
    );
    assert_eq!(
        e.trabajos.encolados().len(),
        1,
        "un solo trabajo activo por cuenta"
    );
}

#[tokio::test]
async fn una_cuenta_detenida_o_sin_historial_lo_explica() {
    let e = entorno();
    let admin = administrador();
    let error = e
        .casos
        .sincronizar(&admin, TipoDeSincronizacion::Rapida, Some(2))
        .await
        .unwrap_err();
    assert!(
        matches!(&error, ErrorDropi::CuentaDetenida(m) if m.contains("pausa")),
        "{error:?}"
    );
    assert!(
        matches!(
            e.casos
                .sincronizar(&admin, TipoDeSincronizacion::Rapida, Some(9))
                .await,
            Err(ErrorDropi::CuentaNoEncontrada)
        ),
        "la de otra empresa no existe"
    );

    {
        let mut cuentas = e.memoria.cuentas.lock().unwrap();
        cuentas[0].1.historial_desde = None;
    }
    let error = e
        .casos
        .sincronizar(&admin, TipoDeSincronizacion::Historial, Some(1))
        .await
        .unwrap_err();
    assert_eq!(campos(&error), ["cuenta"]);
    assert!(
        matches!(
            e.casos
                .sincronizar(&admin, TipoDeSincronizacion::Historial, None)
                .await,
            Err(ErrorDropi::SinCuentas)
        ),
        "ninguna tiene historial"
    );

    e.memoria.cuentas.lock().unwrap()[0].1.token_rechazado_en = Some(momento("2026-12-03T10:00:00Z"));
    assert!(matches!(
        e.casos
            .sincronizar(&admin, TipoDeSincronizacion::Rapida, None)
            .await,
        Err(ErrorDropi::SinCuentas)
    ));
    assert!(e.memoria.solicitudes.lock().unwrap().is_empty());
    assert!(e.trabajos.encolados().is_empty());
}

#[tokio::test]
async fn actualizar_un_pedido_lo_pide_a_su_cuenta() {
    let e = entorno();
    let quien = confirmador([Permiso::GestionarPedidos]);
    e.casos.refrescar_pedido(&quien, 500).await.unwrap();
    assert_eq!(
        *e.memoria.refrescos.lock().unwrap(),
        [(1, 98_874_201, quien.usuario)]
    );
    let trabajos = e.trabajos.encolados();
    assert_eq!(
        (trabajos[0].tipo, trabajos[0].prioridad),
        (TRABAJO_SINCRONIZAR, 10)
    );

    assert!(matches!(
        e.casos
            .refrescar_pedido(&confirmador([Permiso::VerPedidos]), 500)
            .await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(
        matches!(
            e.casos.refrescar_pedido(&quien, 900).await,
            Err(ErrorDropi::PedidoNoEncontrado)
        ),
        "el de otra empresa no existe"
    );
    e.memoria.cuentas.lock().unwrap()[0].1.activa = false;
    assert!(matches!(
        e.casos.refrescar_pedido(&quien, 500).await,
        Err(ErrorDropi::CuentaDetenida(_))
    ));
}

#[tokio::test]
async fn el_estado_lo_ve_quien_ve_o_gestiona_pedidos() {
    let e = entorno();
    let estado = e.casos.estado(&confirmador([Permiso::VerPedidos])).await.unwrap();
    assert_eq!(estado.cuentas.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 2]);
    e.casos
        .ejecuciones(&confirmador([Permiso::GestionarPedidos]), Some(1))
        .await
        .unwrap();
    assert!(matches!(
        e.casos.estado(&confirmador([Permiso::VerValores])).await,
        Err(ErrorDropi::SinPermiso)
    ));
    assert!(matches!(
        e.casos.ejecuciones(&confirmador([]), None).await,
        Err(ErrorDropi::SinPermiso)
    ));
}

#[tokio::test]
async fn con_una_tienda_elegida_el_estado_y_traer_de_dropi_son_de_su_cuenta() {
    // La cuenta 1 es de la tienda 101; la 2 (en pausa), de la 102.
    let e = entorno();
    let en = |tienda| confirmador([Permiso::VerPedidos]).con_tienda(Some(tienda));
    let estado = e.casos.estado(&en(102)).await.unwrap();
    assert_eq!(estado.cuentas.iter().map(|c| c.id).collect::<Vec<_>>(), [2]);
    assert!(estado.conciliaciones.iter().all(|k| k.cuenta == 2));
    assert!(matches!(
        e.casos
            .sincronizar(&en(102), TipoDeSincronizacion::Rapida, None)
            .await,
        Err(ErrorDropi::SinCuentas)
    ));
    assert_eq!(
        e.casos
            .sincronizar(&en(101), TipoDeSincronizacion::Rapida, None)
            .await
            .unwrap(),
        1
    );
    // Una cuenta pedida por su id no depende de la tienda.
    assert!(matches!(
        e.casos
            .sincronizar(&en(101), TipoDeSincronizacion::Rapida, Some(2))
            .await,
        Err(ErrorDropi::CuentaDetenida(_))
    ));
}
