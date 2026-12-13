//! Casos de uso de las plantillas con dobles en memoria: quién ve y quién edita, el tope por empresa, la
//! concurrencia, la auditoría y el aviso a las pantallas. Lo que resuelve la base (la RLS, el nombre único sin
//! tildes) lo prueba `crates/app/tests/gestion.rs`.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion, texto::normalizar};

use super::puertos::{AvisoLeido, Plantilla, RepositorioAvisos, RepositorioPlantillas};
use super::{CasosDeUso, ErrorNotificaciones};
use crate::api::NotificacionesEnMemoria;
use crate::dominio::plantilla::{DatosPlantilla, PLANTILLAS_POR_EMPRESA, PlantillaEscrita};

/// Plantillas en memoria, por empresa; el nombre es único sin tildes ni mayúsculas, como en la base.
#[derive(Debug, Default)]
struct Memoria {
    plantillas: Mutex<Vec<(IdEmpresa, Plantilla)>>,
}

fn ahora() -> Timestamp {
    "2026-12-04T15:00:00Z".parse().unwrap()
}

impl Memoria {
    fn repetido(&self, empresa: IdEmpresa, id: i64, nombre: &str) -> bool {
        self.plantillas
            .lock()
            .unwrap()
            .iter()
            .any(|(e, p)| *e == empresa && p.id != id && normalizar(&p.datos.nombre) == normalizar(nombre))
    }
}

fn duplicado() -> ErrorPersistencia {
    ErrorPersistencia::Duplicado {
        restriccion: "plantilla_nombre_uk".into(),
    }
}

#[async_trait]
impl RepositorioPlantillas<()> for Memoria {
    async fn lista(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        solo_activas: bool,
    ) -> Result<Vec<Plantilla>, ErrorPersistencia> {
        Ok(self
            .plantillas
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| *e == empresa && (p.datos.activa || !solo_activas))
            .map(|(_, p)| p.clone())
            .collect())
    }

    async fn obtener(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Plantilla>, ErrorPersistencia> {
        Ok(self
            .plantillas
            .lock()
            .unwrap()
            .iter()
            .find(|(e, p)| *e == empresa && p.id == id)
            .map(|(_, p)| p.clone()))
    }

    async fn contar(&self, _: &mut (), empresa: IdEmpresa) -> Result<u32, ErrorPersistencia> {
        let n = self
            .plantillas
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .count();
        Ok(u32::try_from(n).unwrap())
    }

    async fn crear(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        datos: &DatosPlantilla,
        _: IdUsuario,
    ) -> Result<Plantilla, ErrorPersistencia> {
        if self.repetido(empresa, 0, &datos.nombre) {
            return Err(duplicado());
        }
        let mut plantillas = self.plantillas.lock().unwrap();
        let plantilla = Plantilla {
            id: i64::try_from(plantillas.len()).unwrap() + 1,
            datos: datos.clone(),
            version: 1,
            actualizado_en: ahora(),
        };
        plantillas.push((empresa, plantilla.clone()));
        Ok(plantilla)
    }

    async fn editar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosPlantilla,
        _: IdUsuario,
    ) -> Result<Option<Plantilla>, ErrorPersistencia> {
        if self.repetido(empresa, id, &datos.nombre) {
            return Err(duplicado());
        }
        let mut plantillas = self.plantillas.lock().unwrap();
        let Some((_, plantilla)) = plantillas
            .iter_mut()
            .find(|(e, p)| *e == empresa && p.id == id && p.version == version)
        else {
            return Ok(None);
        };
        plantilla.datos = datos.clone();
        plantilla.version += 1;
        Ok(Some(plantilla.clone()))
    }

    async fn borrar(&self, _: &mut (), empresa: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia> {
        let mut plantillas = self.plantillas.lock().unwrap();
        let antes = plantillas.len();
        plantillas.retain(|(e, p)| !(*e == empresa && p.id == id));
        Ok(plantillas.len() < antes)
    }
}

/// Los avisos no se usan en estas pruebas.
#[derive(Debug)]
struct SinAvisos;

#[async_trait]
impl RepositorioAvisos<()> for SinAvisos {
    async fn de(
        &self,
        _: &mut (),
        _: IdUsuario,
        _: Option<i64>,
    ) -> Result<Vec<AvisoLeido>, ErrorPersistencia> {
        Ok(Vec::new())
    }

    async fn marcar_leido(
        &self,
        _: &mut (),
        _: IdUsuario,
        _: i64,
        _: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        Ok(false)
    }
}

struct Entorno {
    casos: CasosDeUso<()>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
}

fn entorno() -> Entorno {
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    Entorno {
        casos: CasosDeUso {
            transacciones: Arc::new(SinTransaccion),
            avisos: Arc::new(SinAvisos),
            plantillas: Arc::new(Memoria::default()),
            auditoria: auditoria.clone(),
            eventos: notificaciones.clone(),
            reloj: Arc::new(RelojFijo(ahora())),
        },
        auditoria,
        notificaciones,
    }
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn administrador(empresa: i64) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(empresa),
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

fn datos(nombre: &str, activa: bool) -> DatosPlantilla {
    DatosPlantilla::nuevos(PlantillaEscrita {
        nombre,
        contexto: crate::dominio::plantilla::Contexto::Confirmacion,
        para_aviso: Some(1),
        con_anticipo: None,
        filtro_producto: None,
        mensaje: "Hola {nombre}",
        datos: &[],
        activa,
        orden: 0,
    })
    .unwrap()
}

#[tokio::test]
async fn quien_gestiona_ve_las_activas_y_el_administrador_todas() {
    let e = entorno();
    let admin = administrador(1);
    e.casos
        .crear_plantilla(&admin, datos("Aviso 1", true), ip())
        .await
        .unwrap();
    e.casos
        .crear_plantilla(&admin, datos("Vieja", false), ip())
        .await
        .unwrap();
    e.casos
        .crear_plantilla(&administrador(2), datos("De otra", true), ip())
        .await
        .unwrap();

    assert_eq!(e.casos.plantillas(&admin).await.unwrap().len(), 2);
    let activas = e
        .casos
        .plantillas(&confirmador([Permiso::GestionarPedidos]))
        .await
        .unwrap();
    let nombres: Vec<&str> = activas.iter().map(|p| p.datos.nombre.as_str()).collect();
    assert_eq!(nombres, ["Aviso 1"]);
    assert!(matches!(
        e.casos.plantillas(&confirmador([Permiso::VerPedidos])).await,
        Err(ErrorNotificaciones::SinPermiso)
    ));
}

#[tokio::test]
async fn solo_un_administrador_las_cambia_y_cada_cambio_queda_auditado() {
    let e = entorno();
    let todo = confirmador(Permiso::TODOS.iter().copied());
    assert!(matches!(
        e.casos.crear_plantilla(&todo, datos("Aviso 1", true), ip()).await,
        Err(ErrorNotificaciones::SinPermiso)
    ));

    let admin = administrador(1);
    let creada = e
        .casos
        .crear_plantilla(&admin, datos("Aviso 1", true), ip())
        .await
        .unwrap();
    for intento in [
        e.casos
            .editar_plantilla(&todo, creada.id, 1, datos("Otra", true), ip())
            .await
            .map(|_| ()),
        e.casos.borrar_plantilla(&todo, creada.id, ip()).await,
    ] {
        assert!(matches!(intento, Err(ErrorNotificaciones::SinPermiso)));
    }
    let editada = e
        .casos
        .editar_plantilla(&admin, creada.id, 1, datos("Aviso 1 con anticipo", false), ip())
        .await
        .unwrap();
    assert_eq!(editada.version, 2);
    e.casos.borrar_plantilla(&admin, creada.id, ip()).await.unwrap();

    assert_eq!(
        e.auditoria.acciones(),
        ["plantilla.creada", "plantilla.editada", "plantilla.borrada"]
    );
    let editada = &e.auditoria.entradas()[1];
    assert_eq!(editada.antes.as_ref().unwrap()["nombre"], "Aviso 1");
    assert_eq!(editada.despues.as_ref().unwrap()["activa"], false);
    assert_eq!(e.notificaciones.temas(), ["plantillas"; 3]);
}

#[tokio::test]
async fn una_version_vieja_o_un_nombre_repetido_no_cambian_nada() {
    let e = entorno();
    let admin = administrador(1);
    let primera = e
        .casos
        .crear_plantilla(&admin, datos("Aviso 1", true), ip())
        .await
        .unwrap();
    e.casos
        .crear_plantilla(&admin, datos("Aviso 2", true), ip())
        .await
        .unwrap();

    let vieja = e
        .casos
        .editar_plantilla(&admin, primera.id, 7, datos("Nueva", true), ip())
        .await;
    assert!(matches!(vieja, Err(ErrorNotificaciones::Cambiado)));
    let repetida = e
        .casos
        .editar_plantilla(&admin, primera.id, 1, datos("AVISO 2", true), ip())
        .await;
    assert!(matches!(repetida, Err(ErrorNotificaciones::PlantillaRepetida)));
    let repetida = e
        .casos
        .crear_plantilla(&admin, datos("aviso  1", true), ip())
        .await;
    assert!(matches!(repetida, Err(ErrorNotificaciones::PlantillaRepetida)));
    let ajena = e
        .casos
        .borrar_plantilla(&administrador(2), primera.id, ip())
        .await;
    assert!(matches!(ajena, Err(ErrorNotificaciones::PlantillaNoEncontrada)));
    assert_eq!(e.auditoria.acciones().len(), 2, "solo las dos creadas");
}

#[tokio::test]
async fn una_empresa_tiene_hasta_60_plantillas() {
    let e = entorno();
    let admin = administrador(1);
    for i in 0..PLANTILLAS_POR_EMPRESA {
        e.casos
            .crear_plantilla(&admin, datos(&format!("Plantilla {i}"), true), ip())
            .await
            .unwrap();
    }
    let otra = e
        .casos
        .crear_plantilla(&admin, datos("Una más", true), ip())
        .await;
    assert!(matches!(otra, Err(ErrorNotificaciones::DemasiadasPlantillas)));
    // El tope es por empresa.
    e.casos
        .crear_plantilla(&administrador(2), datos("Una más", true), ip())
        .await
        .unwrap();
}
