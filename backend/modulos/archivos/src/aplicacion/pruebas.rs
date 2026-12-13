//! Casos de uso con dobles en memoria (`C = ()`).

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion};

use super::puertos::{Almacen, Archivo, Firmas, NuevoArchivo, RepositorioArchivos};
use super::{CasosDeUso, ErrorArchivos, VIGENCIA_DEL_ENLACE};
use crate::dominio::TipoArchivo;

#[derive(Debug, Default)]
struct Memoria {
    archivos: Mutex<Vec<(IdEmpresa, Archivo)>>,
    contenido: Mutex<HashMap<String, Vec<u8>>>,
    falla_la_base: Mutex<bool>,
}

#[derive(Debug, Clone, Default)]
struct Doble(Arc<Memoria>);

#[async_trait]
impl RepositorioArchivos<()> for Doble {
    async fn guardar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        nuevo: &NuevoArchivo,
    ) -> Result<Archivo, ErrorPersistencia> {
        if *self.0.falla_la_base.lock().unwrap() {
            return Err(ErrorPersistencia::Otro("la base no responde".into()));
        }
        let mut archivos = self.0.archivos.lock().unwrap();
        let archivo = Archivo {
            id: i64::try_from(archivos.len()).unwrap() + 1,
            tipo: nuevo.tipo,
            tamano: nuevo.tamano,
            nombre: nuevo.nombre.clone(),
            ruta: nuevo.ruta.clone(),
            subido_por: nuevo.subido_por,
            subido_en: ahora(),
        };
        archivos.push((empresa, archivo.clone()));
        Ok(archivo)
    }

    async fn obtener(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Archivo>, ErrorPersistencia> {
        Ok(self
            .0
            .archivos
            .lock()
            .unwrap()
            .iter()
            .find(|(e, a)| *e == empresa && a.id == id)
            .map(|(_, a)| a.clone()))
    }
}

#[async_trait]
impl Almacen for Doble {
    async fn escribir(&self, empresa: IdEmpresa, contenido: &[u8]) -> Result<String, ErrorPersistencia> {
        let mut guardado = self.0.contenido.lock().unwrap();
        let ruta = format!("{}/{:032x}", empresa.valor(), guardado.len());
        guardado.insert(ruta.clone(), contenido.to_vec());
        Ok(ruta)
    }

    async fn leer(&self, ruta: &str) -> Result<Option<Vec<u8>>, ErrorPersistencia> {
        Ok(self.0.contenido.lock().unwrap().get(ruta).cloned())
    }

    async fn borrar(&self, ruta: &str) -> Result<(), ErrorPersistencia> {
        self.0.contenido.lock().unwrap().remove(ruta);
        Ok(())
    }
}

/// Firma de mentiras: `empresa-archivo-vence`.
#[derive(Debug)]
struct FirmaSimple;

impl Firmas for FirmaSimple {
    fn firmar(&self, empresa: IdEmpresa, archivo: i64, vence: i64) -> String {
        format!("{}-{archivo}-{vence}", empresa.valor())
    }

    fn verificar(&self, empresa: IdEmpresa, archivo: i64, vence: i64, firma: &str) -> bool {
        self.firmar(empresa, archivo, vence) == firma
    }
}

fn ahora() -> Timestamp {
    "2026-12-04T15:00:00Z".parse().unwrap()
}

fn casos(memoria: &Doble, en: Timestamp) -> CasosDeUso<()> {
    CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        repositorio: Arc::new(memoria.clone()),
        almacen: Arc::new(memoria.clone()),
        firmas: Arc::new(FirmaSimple),
        reloj: Arc::new(RelojFijo(en)),
    }
}

fn confirmador(empresa: i64, permisos: impl IntoIterator<Item = Permiso>) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(empresa),
        IdUsuario::nuevo(20),
        Rol::Confirmador,
        false,
        permisos,
    )
}

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F'];

#[tokio::test]
async fn sube_un_comprobante_y_se_descarga_con_el_enlace() {
    let memoria = Doble::default();
    let casos = casos(&memoria, ahora());
    let actor = confirmador(3, [Permiso::GestionarPedidos]);
    let subido = casos.subir(&actor, JPEG, Some("fotos/recibo.jpg")).await.unwrap();
    assert_eq!(subido.archivo.tipo, TipoArchivo::Jpeg);
    assert_eq!(subido.archivo.nombre.as_deref(), Some("recibo.jpg"));
    assert_eq!(subido.archivo.tamano, 10);
    let vence = ahora().as_second() + VIGENCIA_DEL_ENLACE;
    assert_eq!(
        subido.url,
        format!("/api/v1/archivos/3/1?vence={vence}&firma=3-1-{vence}")
    );

    let descarga = casos
        .descargar(IdEmpresa::nuevo(3), 1, vence, &format!("3-1-{vence}"))
        .await
        .unwrap();
    assert_eq!(descarga.contenido, JPEG);
}

#[tokio::test]
async fn solo_sube_quien_gestiona_pedidos_y_solo_imagenes_o_pdf() {
    let memoria = Doble::default();
    let casos = casos(&memoria, ahora());
    let lector = confirmador(3, [Permiso::VerPedidos]);
    assert!(matches!(
        casos.subir(&lector, JPEG, None).await,
        Err(ErrorArchivos::SinPermiso)
    ));
    let actor = confirmador(3, [Permiso::GestionarPedidos]);
    let error = casos
        .subir(&actor, b"<svg onload=alert(1)>", Some("x.jpg"))
        .await
        .unwrap_err();
    assert_eq!(nucleo::ErrorDeAplicacion::codigo(&error), "tipo_de_archivo");
    let error = casos.subir(&actor, b"", None).await.unwrap_err();
    assert_eq!(nucleo::ErrorDeAplicacion::codigo(&error), "archivo_vacio");
    assert!(memoria.0.contenido.lock().unwrap().is_empty());
}

#[tokio::test]
async fn si_la_base_falla_el_contenido_no_queda_en_el_disco() {
    let memoria = Doble::default();
    *memoria.0.falla_la_base.lock().unwrap() = true;
    let casos = casos(&memoria, ahora());
    let actor = confirmador(3, [Permiso::GestionarPedidos]);
    assert!(casos.subir(&actor, b"%PDF-1.4", None).await.is_err());
    assert!(memoria.0.contenido.lock().unwrap().is_empty());
}

#[tokio::test]
async fn el_enlace_no_sirve_para_otra_empresa_otro_archivo_ni_vencido() {
    let memoria = Doble::default();
    let actor = confirmador(3, [Permiso::GestionarPedidos]);
    casos(&memoria, ahora()).subir(&actor, JPEG, None).await.unwrap();
    let vence = ahora().as_second() + VIGENCIA_DEL_ENLACE;
    let firma = format!("3-1-{vence}");
    let ahora_mismo = casos(&memoria, ahora());
    for (empresa, archivo) in [(4, 1), (3, 2)] {
        let error = ahora_mismo
            .descargar(IdEmpresa::nuevo(empresa), archivo, vence, &firma)
            .await
            .unwrap_err();
        assert!(
            matches!(error, ErrorArchivos::NoEncontrado),
            "{empresa} {archivo}"
        );
    }
    // La empresa 4 con su propia firma tampoco ve el archivo de la 3.
    let error = ahora_mismo
        .descargar(IdEmpresa::nuevo(4), 1, vence, &format!("4-1-{vence}"))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorArchivos::NoEncontrado));

    let mas_tarde = casos(
        &memoria,
        ahora()
            .checked_add(jiff::SignedDuration::from_secs(VIGENCIA_DEL_ENLACE + 1))
            .unwrap(),
    );
    let error = mas_tarde
        .descargar(IdEmpresa::nuevo(3), 1, vence, &firma)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorArchivos::EnlaceVencido));
}
