//! Casos de uso con dobles en memoria y un reloj que se puede adelantar.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::SesionActiva;
use jiff::{SignedDuration, Timestamp};
use nucleo::{ErrorPersistencia, IdUsuario, Reloj, SinTransaccion};
use plataforma::seguridad;

use super::puertos::*;
use super::{CasosDeUso, Credenciales, ErrorIdentidad};
use crate::api::{Cuentas, DatosCuentaNueva};

#[derive(Debug)]
struct RelojAjustable(Mutex<Timestamp>);

impl RelojAjustable {
    fn adelantar(&self, duracion: SignedDuration) {
        if let Ok(mut t) = self.0.lock() {
            *t += duracion;
        }
    }
}

impl Reloj for RelojAjustable {
    fn ahora(&self) -> Timestamp {
        *self.0.lock().unwrap()
    }
}

#[derive(Debug, Clone)]
struct CuentaGuardada {
    id: IdUsuario,
    usuario: String,
    nombre: String,
    hash: Option<String>,
    activa: bool,
    es_super: bool,
    intentos: i16,
    bloqueado_hasta: Option<Timestamp>,
}

#[derive(Debug, Clone)]
struct SesionGuardada {
    id: i64,
    nueva: SesionNueva,
    ultimo_uso_en: Timestamp,
    expira_en: Timestamp,
    revocada: bool,
}

#[derive(Debug, Clone)]
struct EnlaceGuardado {
    id: i64,
    nuevo: EnlaceNuevo,
    usado: bool,
}

#[derive(Debug, Default)]
struct Memoria {
    cuentas: Mutex<Vec<CuentaGuardada>>,
    sesiones: Mutex<Vec<SesionGuardada>>,
    enlaces: Mutex<Vec<EnlaceGuardado>>,
}

fn cuenta_publica(c: &CuentaGuardada) -> Cuenta {
    Cuenta {
        id: c.id,
        usuario: c.usuario.clone(),
        nombre: c.nombre.clone(),
        activa: c.activa,
        tiene_contrasena: c.hash.is_some(),
        es_superadministrador: c.es_super,
    }
}

#[async_trait]
impl RepositorioCuentas<()> for Memoria {
    async fn para_entrar(
        &self,
        _: &mut (),
        usuario: &str,
    ) -> Result<Option<CuentaParaEntrar>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .find(|c| c.usuario == usuario)
            .map(|c| CuentaParaEntrar {
                id: c.id,
                nombre: c.nombre.clone(),
                hash: c.hash.clone(),
                activa: c.activa,
                es_superadministrador: c.es_super,
                intentos_fallidos: c.intentos,
                bloqueado_hasta: c.bloqueado_hasta,
            }))
    }
    async fn anotar_fallo(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        intentos: i16,
        hasta: Option<Timestamp>,
    ) -> Result<(), ErrorPersistencia> {
        let mut cuentas = self.cuentas.lock().unwrap();
        let c = cuentas.iter_mut().find(|c| c.id == cuenta).unwrap();
        c.intentos = intentos;
        c.bloqueado_hasta = hasta;
        Ok(())
    }
    async fn anotar_acceso(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        _: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        let mut cuentas = self.cuentas.lock().unwrap();
        let c = cuentas.iter_mut().find(|c| c.id == cuenta).unwrap();
        c.intentos = 0;
        c.bloqueado_hasta = None;
        Ok(())
    }
    async fn crear(&self, _: &mut (), nueva: CuentaNueva) -> Result<IdUsuario, ErrorPersistencia> {
        let mut cuentas = self.cuentas.lock().unwrap();
        if cuentas.iter().any(|c| c.usuario == nueva.usuario.como_texto()) {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "usuario_usuario_uk".into(),
            });
        }
        let id = IdUsuario::nuevo(i64::try_from(cuentas.len()).unwrap() + 1);
        cuentas.push(CuentaGuardada {
            id,
            usuario: nueva.usuario.como_texto().into(),
            nombre: nueva.nombre.como_texto().into(),
            hash: nueva.hash,
            activa: true,
            es_super: nueva.es_superadministrador,
            intentos: 0,
            bloqueado_hasta: None,
        });
        Ok(id)
    }
    async fn por_id(&self, _: &mut (), cuenta: IdUsuario) -> Result<Option<Cuenta>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .find(|c| c.id == cuenta)
            .map(cuenta_publica))
    }
    async fn por_usuario(&self, _: &mut (), usuario: &str) -> Result<Option<Cuenta>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .find(|c| c.usuario == usuario)
            .map(cuenta_publica))
    }
    async fn varias(&self, _: &mut (), cuentas: &[IdUsuario]) -> Result<Vec<Cuenta>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .filter(|c| cuentas.contains(&c.id))
            .map(cuenta_publica)
            .collect())
    }
    async fn huella_de(&self, _: &mut (), cuenta: IdUsuario) -> Result<Option<String>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .find(|c| c.id == cuenta)
            .and_then(|c| c.hash.clone()))
    }
    async fn cambiar_contrasena(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        hash: &str,
    ) -> Result<(), ErrorPersistencia> {
        let mut cuentas = self.cuentas.lock().unwrap();
        let c = cuentas.iter_mut().find(|c| c.id == cuenta).unwrap();
        c.hash = Some(hash.into());
        c.intentos = 0;
        c.bloqueado_hasta = None;
        Ok(())
    }
    async fn hacer_superadministrador(&self, _: &mut (), cuenta: IdUsuario) -> Result<(), ErrorPersistencia> {
        self.cuentas
            .lock()
            .unwrap()
            .iter_mut()
            .find(|c| c.id == cuenta)
            .unwrap()
            .es_super = true;
        Ok(())
    }
    async fn superadministradores(&self, _: &mut ()) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.es_super)
            .map(|c| c.id)
            .collect())
    }
}

#[async_trait]
impl RepositorioSesiones<()> for Memoria {
    async fn crear(&self, _: &mut (), nueva: SesionNueva) -> Result<i64, ErrorPersistencia> {
        let mut sesiones = self.sesiones.lock().unwrap();
        let id = i64::try_from(sesiones.len()).unwrap() + 1;
        sesiones.push(SesionGuardada {
            id,
            ultimo_uso_en: nueva.creada_en,
            expira_en: nueva.expira_en,
            nueva,
            revocada: false,
        });
        Ok(id)
    }
    async fn vigente(
        &self,
        _: &mut (),
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<SesionVigente>, ErrorPersistencia> {
        let cuentas = self.cuentas.lock().unwrap();
        Ok(self
            .sesiones
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.nueva.huella == huella && !s.revocada && s.expira_en > ahora)
            .and_then(|s| {
                let c = cuentas.iter().find(|c| c.id == s.nueva.usuario && c.activa)?;
                Some(SesionVigente {
                    id: s.id,
                    usuario: c.id,
                    nombre: c.nombre.clone(),
                    es_superadministrador: c.es_super,
                    recordarme: s.nueva.recordarme,
                    creada_en: s.nueva.creada_en,
                    ultimo_uso_en: s.ultimo_uso_en,
                })
            }))
    }
    async fn tocar(
        &self,
        _: &mut (),
        sesion: i64,
        ahora: Timestamp,
        expira_en: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        let mut sesiones = self.sesiones.lock().unwrap();
        let s = sesiones.iter_mut().find(|s| s.id == sesion).unwrap();
        s.ultimo_uso_en = ahora;
        s.expira_en = expira_en;
        Ok(())
    }
    async fn revocar_por_huella(
        &self,
        _: &mut (),
        huella: [u8; 32],
        _: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        self.sesiones
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|s| s.nueva.huella == huella)
            .for_each(|s| s.revocada = true);
        Ok(())
    }
    async fn revocar_de(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        excepto: Option<i64>,
        _: Timestamp,
    ) -> Result<u64, ErrorPersistencia> {
        let mut n = 0;
        for s in self
            .sesiones
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|s| s.nueva.usuario == cuenta && !s.revocada && Some(s.id) != excepto)
        {
            s.revocada = true;
            n += 1;
        }
        Ok(n)
    }
    async fn revocar_una(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        sesion: i64,
        _: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let mut sesiones = self.sesiones.lock().unwrap();
        match sesiones
            .iter_mut()
            .find(|s| s.id == sesion && s.nueva.usuario == cuenta && !s.revocada)
        {
            Some(s) => {
                s.revocada = true;
                Ok(true)
            }
            None => Ok(false),
        }
    }
    async fn vigentes_de(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Vec<SesionListada>, ErrorPersistencia> {
        Ok(self
            .sesiones
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.nueva.usuario == cuenta && !s.revocada && s.expira_en > ahora)
            .map(|s| SesionListada {
                id: s.id,
                creada_en: s.nueva.creada_en,
                ultimo_uso_en: s.ultimo_uso_en,
                ip: None,
                agente_usuario: None,
            })
            .collect())
    }
}

#[async_trait]
impl RepositorioEnlaces<()> for Memoria {
    async fn crear(&self, _: &mut (), nuevo: EnlaceNuevo) -> Result<(), ErrorPersistencia> {
        let mut enlaces = self.enlaces.lock().unwrap();
        let id = i64::try_from(enlaces.len()).unwrap() + 1;
        enlaces.push(EnlaceGuardado {
            id,
            nuevo,
            usado: false,
        });
        Ok(())
    }
    async fn vigente(
        &self,
        _: &mut (),
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<EnlaceVigente>, ErrorPersistencia> {
        let cuentas = self.cuentas.lock().unwrap();
        Ok(self
            .enlaces
            .lock()
            .unwrap()
            .iter()
            .find(|e| e.nuevo.huella == huella && !e.usado && e.nuevo.expira_en > ahora)
            .map(|e| {
                let c = cuentas.iter().find(|c| c.id == e.nuevo.cuenta).unwrap();
                EnlaceVigente {
                    id: e.id,
                    cuenta: c.id,
                    proposito: e.nuevo.proposito,
                    usuario: c.usuario.clone(),
                    nombre: c.nombre.clone(),
                }
            }))
    }
    async fn marcar_usado(&self, _: &mut (), enlace: i64, _: Timestamp) -> Result<(), ErrorPersistencia> {
        self.enlaces
            .lock()
            .unwrap()
            .iter_mut()
            .find(|e| e.id == enlace)
            .unwrap()
            .usado = true;
        Ok(())
    }
    async fn anular_de(&self, _: &mut (), cuenta: IdUsuario, _: Timestamp) -> Result<(), ErrorPersistencia> {
        self.enlaces
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|e| e.nuevo.cuenta == cuenta)
            .for_each(|e| e.usado = true);
        Ok(())
    }
}

#[derive(Debug, Default)]
struct IntentosDePrueba(Mutex<Vec<String>>);

impl IntentosPorIp for IntentosDePrueba {
    fn excedido(&self, ip: &str) -> bool {
        self.0.lock().unwrap().iter().filter(|x| *x == ip).count() >= 20
    }
    fn anotar_fallo(&self, ip: &str) {
        self.0.lock().unwrap().push(ip.into());
    }
}

struct Escenario {
    casos: CasosDeUso<()>,
    reloj: Arc<RelojAjustable>,
    memoria: Arc<Memoria>,
    auditoria: Arc<AuditoriaEnMemoria>,
}

const CLAVE: &str = "cielo.verde1";

async fn escenario() -> Escenario {
    let reloj = Arc::new(RelojAjustable(Mutex::new(
        "2026-12-01T15:00:00Z".parse().unwrap(),
    )));
    let memoria = Arc::new(Memoria::default());
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let casos = CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        cuentas: memoria.clone(),
        sesiones: memoria.clone(),
        enlaces: memoria.clone(),
        auditoria: auditoria.clone(),
        reloj: reloj.clone(),
        intentos_ip: Arc::new(IntentosDePrueba::default()),
    };
    let datos = DatosCuentaNueva {
        usuario: "ana".into(),
        nombre: "Ana Pérez".into(),
        contrasena: Some(CLAVE.into()),
    };
    Cuentas::crear(&casos, &mut (), datos).await.unwrap();
    Escenario {
        casos,
        reloj,
        memoria,
        auditoria,
    }
}

fn credenciales(contrasena: &str) -> Credenciales {
    Credenciales {
        usuario: " ANA ".into(),
        contrasena: contrasena.into(),
        recordarme: false,
        ip: "203.0.113.9".parse::<IpAddr>().unwrap(),
        agente_usuario: Some("prueba".into()),
    }
}

async fn sesion_de(e: &Escenario, token: &str) -> Option<SesionActiva> {
    e.casos.resolver_sesion(token).await.unwrap()
}

#[tokio::test]
async fn entra_con_su_contrasena_y_salir_revoca_la_sesion() {
    let e = escenario().await;
    let sesion = e.casos.iniciar_sesion(credenciales(CLAVE)).await.unwrap();
    assert_eq!(sesion.cuenta.nombre, "Ana Pérez");
    assert!(seguridad::parece_token(&sesion.token));
    assert_eq!(sesion_de(&e, &sesion.token).await.unwrap().nombre, "Ana Pérez");
    e.casos.cerrar_sesion(&sesion.token).await.unwrap();
    assert!(sesion_de(&e, &sesion.token).await.is_none());
    assert_eq!(e.auditoria.acciones(), ["sesion.iniciada"]);
}

#[tokio::test]
async fn cinco_fallos_bloquean_quince_minutos_aunque_luego_acierte() {
    let e = escenario().await;
    for _ in 0..4 {
        assert!(matches!(
            e.casos.iniciar_sesion(credenciales("equivocada 123")).await,
            Err(ErrorIdentidad::CredencialesInvalidas)
        ));
    }
    assert!(matches!(
        e.casos.iniciar_sesion(credenciales("equivocada 123")).await,
        Err(ErrorIdentidad::DemasiadosIntentos { minutos: 15 })
    ));
    assert!(matches!(
        e.casos.iniciar_sesion(credenciales(CLAVE)).await,
        Err(ErrorIdentidad::DemasiadosIntentos { .. })
    ));
    assert!(e.auditoria.acciones().contains(&"sesion.bloqueada"));

    e.reloj.adelantar(SignedDuration::from_mins(15));
    assert!(e.casos.iniciar_sesion(credenciales(CLAVE)).await.is_ok());
    assert_eq!(e.memoria.cuentas.lock().unwrap()[0].intentos, 0);
}

#[tokio::test]
async fn una_cuenta_que_no_existe_da_el_mismo_error() {
    let e = escenario().await;
    let mut otra = credenciales(CLAVE);
    otra.usuario = "nadie".into();
    assert!(matches!(
        e.casos.iniciar_sesion(otra).await,
        Err(ErrorIdentidad::CredencialesInvalidas)
    ));
    assert_eq!(e.auditoria.acciones(), ["sesion.fallida"]);
}

#[tokio::test]
async fn una_cuenta_bloqueada_por_la_plataforma_no_entra() {
    let e = escenario().await;
    e.memoria.cuentas.lock().unwrap()[0].activa = false;
    assert!(matches!(
        e.casos.iniciar_sesion(credenciales(CLAVE)).await,
        Err(ErrorIdentidad::CuentaBloqueada)
    ));
}

#[tokio::test]
async fn veinte_fallos_desde_una_ip_frenan_esa_ip() {
    let e = escenario().await;
    let mut otra = credenciales("equivocada 123");
    otra.usuario = "nadie".into();
    for _ in 0..20 {
        let _ = e.casos.iniciar_sesion(otra.clone()).await;
    }
    assert!(matches!(
        e.casos.iniciar_sesion(credenciales(CLAVE)).await,
        Err(ErrorIdentidad::DemasiadosIntentos { .. })
    ));
}

#[tokio::test]
async fn la_sesion_vence_a_las_doce_horas_sin_uso_y_nunca_pasa_de_treinta_dias() {
    let e = escenario().await;
    let corta = e.casos.iniciar_sesion(credenciales(CLAVE)).await.unwrap();
    let mut con_recordarme = credenciales(CLAVE);
    con_recordarme.recordarme = true;
    let larga = e.casos.iniciar_sesion(con_recordarme).await.unwrap();
    assert_eq!(larga.max_edad, Some(30 * 24 * 3600));

    e.reloj.adelantar(SignedDuration::from_hours(11));
    assert!(sesion_de(&e, &corta.token).await.is_some(), "usarla la extiende");
    e.reloj.adelantar(SignedDuration::from_hours(11));
    assert!(sesion_de(&e, &corta.token).await.is_some());
    e.reloj.adelantar(SignedDuration::from_hours(13));
    assert!(sesion_de(&e, &corta.token).await.is_none());

    for _ in 0..30 {
        e.reloj.adelantar(SignedDuration::from_hours(24));
        let _ = sesion_de(&e, &larga.token).await;
    }
    assert!(
        sesion_de(&e, &larga.token).await.is_none(),
        "nunca más de 30 días"
    );
}

#[tokio::test]
async fn cambiar_la_contrasena_exige_la_actual_y_cierra_las_demas_sesiones() {
    let e = escenario().await;
    let esta = e.casos.iniciar_sesion(credenciales(CLAVE)).await.unwrap();
    let otra = e.casos.iniciar_sesion(credenciales(CLAVE)).await.unwrap();
    let activa = sesion_de(&e, &esta.token).await.unwrap();
    let ip: IpAddr = "203.0.113.9".parse().unwrap();

    let error = e
        .casos
        .cambiar_contrasena(&activa, "no es".into(), "otra.clave2".into(), ip)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorIdentidad::Datos(ref campos) if campos[0].campo == "actual"));
    e.casos
        .cambiar_contrasena(&activa, CLAVE.into(), "otra.clave2".into(), ip)
        .await
        .unwrap();
    assert!(sesion_de(&e, &esta.token).await.is_some());
    assert!(sesion_de(&e, &otra.token).await.is_none());
    assert!(e.casos.iniciar_sesion(credenciales("otra.clave2")).await.is_ok());
}

#[tokio::test]
async fn el_enlace_de_activacion_sirve_una_sola_vez_y_abre_sesion() {
    let e = escenario().await;
    let (cuenta, enlace) = e
        .casos
        .crear_superadministrador("operacion", "Operación Notiasis")
        .await
        .unwrap();
    let enlace = enlace.unwrap();
    assert!(
        e.memoria
            .cuentas
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.id == cuenta && c.es_super && c.hash.is_none())
    );
    let ip: IpAddr = "203.0.113.9".parse().unwrap();

    assert_eq!(
        e.casos.consultar_enlace(&enlace.codigo).await.unwrap().usuario,
        "operacion"
    );
    assert!(matches!(
        e.casos
            .usar_enlace(&enlace.codigo, "corta".into(), ip, None)
            .await,
        Err(ErrorIdentidad::Datos(_))
    ));
    let sesion = e
        .casos
        .usar_enlace(&enlace.codigo, "mi.clave9".into(), ip, None)
        .await
        .unwrap();
    assert!(sesion.cuenta.es_superadministrador);
    assert!(matches!(
        e.casos
            .usar_enlace(&enlace.codigo, "mi.clave9".into(), ip, None)
            .await,
        Err(ErrorIdentidad::EnlaceInvalido)
    ));
}

#[tokio::test]
async fn un_enlace_vencido_no_sirve() {
    let e = escenario().await;
    let enlace = Cuentas::generar_enlace(
        &e.casos,
        &mut (),
        IdUsuario::nuevo(1),
        Proposito::Recuperacion,
        None,
    )
    .await
    .unwrap();
    e.reloj.adelantar(SignedDuration::from_mins(61));
    assert!(matches!(
        e.casos.consultar_enlace(&enlace.codigo).await,
        Err(ErrorIdentidad::EnlaceInvalido)
    ));
}

#[tokio::test]
async fn crear_una_cuenta_valida_los_datos_y_el_usuario_repetido() {
    let e = escenario().await;
    let repetida = DatosCuentaNueva {
        usuario: "Ana".into(),
        nombre: "Otra Ana".into(),
        contrasena: None,
    };
    assert!(matches!(
        Cuentas::crear(&e.casos, &mut (), repetida).await,
        Err(ErrorIdentidad::UsuarioRepetido)
    ));
    let mala = DatosCuentaNueva {
        usuario: "a b".into(),
        nombre: "X".into(),
        contrasena: Some("corta".into()),
    };
    assert!(
        matches!(Cuentas::crear(&e.casos, &mut (), mala).await, Err(ErrorIdentidad::Datos(ref c)) if c.len() == 3)
    );
}

#[tokio::test]
async fn cambiar_la_contrasena_cuenta_los_errores_en_el_limite_por_ip() {
    let e = escenario().await;
    let sesion = e.casos.iniciar_sesion(credenciales(CLAVE)).await.unwrap();
    let activa = sesion_de(&e, &sesion.token).await.unwrap();
    let ip: IpAddr = "198.51.100.7".parse().unwrap();
    for _ in 0..20 {
        let error = e
            .casos
            .cambiar_contrasena(&activa, "no es".into(), "otra.clave2".into(), ip)
            .await
            .unwrap_err();
        assert!(matches!(error, ErrorIdentidad::Datos(_)));
    }
    // Con la IP frenada, ni la contraseña correcta pasa (y nada cambia).
    assert!(matches!(
        e.casos
            .cambiar_contrasena(&activa, CLAVE.into(), "otra.clave2".into(), ip)
            .await,
        Err(ErrorIdentidad::DemasiadosIntentos { minutos: 15 })
    ));
    assert!(e.casos.iniciar_sesion(credenciales(CLAVE)).await.is_ok());
}

#[tokio::test]
async fn el_enlace_de_una_cuenta_bloqueada_no_se_gasta_ni_cambia_la_contrasena() {
    let e = escenario().await;
    let enlace = Cuentas::generar_enlace(
        &e.casos,
        &mut (),
        IdUsuario::nuevo(1),
        Proposito::Recuperacion,
        None,
    )
    .await
    .unwrap();
    let hash_antes = e.memoria.cuentas.lock().unwrap()[0].hash.clone();
    e.memoria.cuentas.lock().unwrap()[0].activa = false;
    let ip: IpAddr = "203.0.113.9".parse().unwrap();

    assert!(matches!(
        e.casos
            .usar_enlace(&enlace.codigo, "nueva.clave3".into(), ip, None)
            .await,
        Err(ErrorIdentidad::CuentaBloqueada)
    ));
    assert_eq!(e.memoria.cuentas.lock().unwrap()[0].hash, hash_antes);
    assert!(e.casos.consultar_enlace(&enlace.codigo).await.is_ok());
}

#[tokio::test]
async fn un_enlace_nuevo_anula_el_anterior() {
    let e = escenario().await;
    let mut enlaces = Vec::new();
    for _ in 0..2 {
        let enlace = Cuentas::generar_enlace(
            &e.casos,
            &mut (),
            IdUsuario::nuevo(1),
            Proposito::Recuperacion,
            None,
        )
        .await
        .unwrap();
        enlaces.push(enlace);
    }
    let [primero, segundo] = &enlaces[..] else {
        unreachable!()
    };
    assert!(matches!(
        e.casos.consultar_enlace(&primero.codigo).await,
        Err(ErrorIdentidad::EnlaceInvalido)
    ));
    assert_eq!(
        e.casos.consultar_enlace(&segundo.codigo).await.unwrap().proposito,
        Proposito::Recuperacion
    );
}

#[tokio::test]
async fn nadie_cierra_la_sesion_de_otra_cuenta() {
    let e = escenario().await;
    let de_ana = e.casos.iniciar_sesion(credenciales(CLAVE)).await.unwrap();
    let ana = sesion_de(&e, &de_ana.token).await.unwrap();
    let (_, enlace) = e
        .casos
        .crear_superadministrador("operacion", "Operación Notiasis")
        .await
        .unwrap();
    let ip: IpAddr = "203.0.113.9".parse().unwrap();
    let de_otra = e
        .casos
        .usar_enlace(&enlace.unwrap().codigo, "mi.clave9".into(), ip, None)
        .await
        .unwrap();
    let otra = sesion_de(&e, &de_otra.token).await.unwrap();

    assert!(matches!(
        e.casos.cerrar_mi_sesion(&otra, ana.sesion).await,
        Err(ErrorIdentidad::SesionNoEncontrada)
    ));
    assert!(sesion_de(&e, &de_ana.token).await.is_some());
    e.casos.cerrar_mi_sesion(&ana, ana.sesion).await.unwrap();
    assert!(sesion_de(&e, &de_ana.token).await.is_none());
}

#[tokio::test]
async fn una_cuenta_que_ya_existe_pasa_a_superadministradora_sin_enlace() {
    let e = escenario().await;
    let (cuenta, enlace) = e
        .casos
        .crear_superadministrador(" ANA ", "Otro Nombre")
        .await
        .unwrap();
    assert_eq!(cuenta, IdUsuario::nuevo(1));
    assert!(enlace.is_none());
    let guardada = e.memoria.cuentas.lock().unwrap()[0].clone();
    assert!(guardada.es_super);
    assert_eq!(guardada.nombre, "Ana Pérez");
    assert!(e.auditoria.acciones().contains(&"cuenta.superadministrador"));
}

#[tokio::test]
async fn soporte_genera_el_enlace_de_cualquier_cuenta_desde_la_consola() {
    let e = escenario().await;
    let enlace = e.casos.enlace_desde_consola(" ANA ").await.unwrap();
    assert_eq!(enlace.proposito, Proposito::Recuperacion, "ya tiene contraseña");
    assert_eq!(
        e.casos.consultar_enlace(&enlace.codigo).await.unwrap().usuario,
        "ana"
    );
    e.casos
        .crear_superadministrador("operacion", "Operación Notiasis")
        .await
        .unwrap();
    assert_eq!(
        e.casos.enlace_desde_consola("operacion").await.unwrap().proposito,
        Proposito::Activacion,
        "aún no define su contraseña"
    );
    assert!(matches!(
        e.casos.enlace_desde_consola("nadie").await,
        Err(ErrorIdentidad::CuentaNoEncontrada)
    ));
    assert!(e.auditoria.acciones().contains(&"cuenta.enlace_generado"));
}
