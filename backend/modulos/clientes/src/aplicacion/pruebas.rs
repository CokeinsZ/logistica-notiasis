//! Casos de uso con dobles en memoria: permisos, una marca vigente por tipo, quién la quita, auditoría y avisos en
//! vivo. Lo que resuelve la base (la RLS, borrar las marcas con el cliente) lo prueba `crates/app/tests/clientes.rs`.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use notificaciones::api::NotificacionesEnMemoria;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, SinTransaccion};

use super::puertos::{Marca, Marcas};
use super::{CasosDeUso, ErrorClientes};
use crate::api::Equipo;
use crate::dominio::marca::{DatosMarca, TipoDeMarca};

#[derive(Debug, Default)]
struct Memoria {
    /// (empresa, cliente)
    clientes: Vec<(i64, i64)>,
    /// (empresa, marca, vigente)
    marcas: Mutex<Vec<(i64, Marca, bool)>>,
}

#[async_trait]
impl Marcas<()> for Memoria {
    async fn existe(&self, _: &mut (), empresa: IdEmpresa, cliente: i64) -> Result<bool, ErrorPersistencia> {
        Ok(self.clientes.contains(&(empresa.valor(), cliente)))
    }

    async fn vigentes(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<Vec<Marca>, ErrorPersistencia> {
        let mut lista: Vec<Marca> = self
            .marcas
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, m, vigente)| *e == empresa.valor() && *vigente && clientes.contains(&m.cliente))
            .map(|(_, m, _)| m.clone())
            .collect();
        lista.sort_by_key(|m| (m.cliente, m.datos.tipo));
        Ok(lista)
    }

    async fn marca(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Marca>, ErrorPersistencia> {
        Ok(self
            .marcas
            .lock()
            .unwrap()
            .iter()
            .find(|(e, m, vigente)| *e == empresa.valor() && m.id == id && *vigente)
            .map(|(_, m, _)| m.clone()))
    }

    async fn marcar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        cliente: i64,
        datos: &DatosMarca,
        por: IdUsuario,
    ) -> Result<Marca, ErrorPersistencia> {
        let mut marcas = self.marcas.lock().unwrap();
        if marcas
            .iter()
            .any(|(_, m, vigente)| *vigente && m.cliente == cliente && m.datos.tipo == datos.tipo)
        {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "marca_vigente_uk".into(),
            });
        }
        let marca = Marca {
            id: i64::try_from(marcas.len()).unwrap() + 1,
            cliente,
            datos: datos.clone(),
            creada_por: por,
            creada_en: Timestamp::UNIX_EPOCH,
        };
        marcas.push((empresa.valor(), marca.clone(), true));
        Ok(marca)
    }

    async fn retirar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        _: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let mut marcas = self.marcas.lock().unwrap();
        Ok(marcas
            .iter_mut()
            .find(|(e, m, vigente)| *e == empresa.valor() && m.id == id && *vigente)
            .map(|(_, _, vigente)| *vigente = false)
            .is_some())
    }
}

#[async_trait]
impl Equipo<()> for Memoria {
    async fn nombres(
        &self,
        _: &mut (),
        _: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        Ok(usuarios
            .iter()
            .map(|u| (*u, format!("Persona {}", u.valor())))
            .collect())
    }
}

struct Entorno {
    casos: CasosDeUso<()>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
}

/// La empresa 1 tiene los clientes 1 y 2; la 2, el 3.
fn entorno() -> Entorno {
    let memoria = Arc::new(Memoria {
        clientes: vec![(1, 1), (1, 2), (2, 3)],
        ..Memoria::default()
    });
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    Entorno {
        casos: CasosDeUso {
            transacciones: Arc::new(SinTransaccion),
            marcas: memoria.clone(),
            equipo: memoria,
            auditoria: auditoria.clone(),
            eventos: notificaciones.clone(),
        },
        auditoria,
        notificaciones,
    }
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn administrador() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(10),
        Rol::Administrador,
        true,
        [],
    )
}

fn persona(usuario: i64, permisos: impl IntoIterator<Item = Permiso>) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(usuario),
        Rol::Confirmador,
        false,
        permisos,
    )
}

fn marca(tipo: &str) -> DatosMarca {
    DatosMarca::nueva(tipo, "Devolvió dos pedidos").unwrap()
}

#[tokio::test]
async fn quien_gestiona_marca_y_la_quita_quien_la_puso_o_un_administrador() {
    let e = entorno();
    let pepa = persona(20, [Permiso::GestionarPedidos]);
    let lina = persona(21, [Permiso::GestionarPedidos]);

    let (fraude, nombre) = e.casos.marcar(&pepa, 1, marca("fraude"), ip()).await.unwrap();
    assert_eq!(nombre, "Persona 20");
    let (anticipo, _) = e
        .casos
        .marcar(&lina, 1, marca("requiere_anticipo"), ip())
        .await
        .unwrap();
    assert!(matches!(
        e.casos.marcar(&lina, 1, marca("fraude"), ip()).await,
        Err(ErrorClientes::MarcaRepetida)
    ));

    // En el orden de los tipos; cada una la puede quitar quien la puso.
    let vistas = e.casos.marcas(&pepa, 1).await.unwrap();
    let tipos: Vec<(TipoDeMarca, bool)> = vistas.marcas.iter().map(|(m, q)| (m.datos.tipo, *q)).collect();
    assert_eq!(
        tipos,
        [
            (TipoDeMarca::RequiereAnticipo, false),
            (TipoDeMarca::Fraude, true)
        ]
    );
    assert_eq!(vistas.nombres[&IdUsuario::nuevo(21)], "Persona 21");

    assert!(matches!(
        e.casos.quitar_marca(&lina, 1, fraude.id, ip()).await,
        Err(ErrorClientes::MarcaAjena)
    ));
    // Con el cliente equivocado en la ruta, no existe.
    assert!(matches!(
        e.casos.quitar_marca(&pepa, 2, fraude.id, ip()).await,
        Err(ErrorClientes::MarcaNoEncontrada)
    ));
    e.casos.quitar_marca(&pepa, 1, fraude.id, ip()).await.unwrap();
    e.casos
        .quitar_marca(&administrador(), 1, anticipo.id, ip())
        .await
        .unwrap();
    assert!(matches!(
        e.casos.quitar_marca(&pepa, 1, fraude.id, ip()).await,
        Err(ErrorClientes::MarcaNoEncontrada)
    ));
    assert!(e.casos.marcas(&pepa, 1).await.unwrap().marcas.is_empty());
    // Quitada, se puede volver a poner.
    e.casos.marcar(&pepa, 1, marca("fraude"), ip()).await.unwrap();

    assert_eq!(
        e.auditoria.acciones(),
        [
            "cliente.marcado",
            "cliente.marcado",
            "cliente.marca_quitada",
            "cliente.marca_quitada",
            "cliente.marcado"
        ]
    );
    // La auditoría guarda el tipo, no el motivo.
    let entrada = &e.auditoria.entradas()[0];
    assert_eq!(entrada.entidad_id, "1");
    assert_eq!(entrada.despues.as_ref().unwrap()["tipo"], "fraude");
    assert!(entrada.despues.as_ref().unwrap().get("motivo").is_none());
    assert!(e.notificaciones.temas().iter().all(|t| *t == "clientes"));
    assert_eq!(e.notificaciones.temas().len(), 5);
}

#[tokio::test]
async fn las_ve_quien_ve_clientes_y_nada_cruza_de_empresa() {
    let e = entorno();
    let pepa = persona(20, [Permiso::GestionarPedidos]);
    e.casos.marcar(&pepa, 1, marca("preferente"), ip()).await.unwrap();

    let lectora = persona(30, [Permiso::VerPedidos, Permiso::VerClientes]);
    let vistas = e.casos.marcas(&lectora, 1).await.unwrap();
    assert_eq!(vistas.marcas.len(), 1);
    assert!(!vistas.marcas[0].1, "sin gestionar_pedidos no la quita");
    assert!(matches!(
        e.casos.marcar(&lectora, 1, marca("fraude"), ip()).await,
        Err(ErrorClientes::SinPermiso)
    ));
    let sin_clientes = persona(31, [Permiso::VerPedidos]);
    assert!(matches!(
        e.casos.marcas(&sin_clientes, 1).await,
        Err(ErrorClientes::SinPermiso)
    ));

    // El cliente 3 es de la empresa 2.
    assert!(matches!(
        e.casos.marcas(&pepa, 3).await,
        Err(ErrorClientes::ClienteNoEncontrado)
    ));
    assert!(matches!(
        e.casos.marcar(&pepa, 3, marca("fraude"), ip()).await,
        Err(ErrorClientes::ClienteNoEncontrado)
    ));
}
