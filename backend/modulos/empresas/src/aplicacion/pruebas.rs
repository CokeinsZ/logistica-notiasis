//! Casos de uso con dobles en memoria.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol, SesionActiva};
use identidad::api::{Cuentas, CuentasEnMemoria, Proposito};
use jiff::Timestamp;
use notificaciones::api::{NotificacionesEnMemoria, TipoAviso};
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion};

use super::equipo::{AccionMiembro, CambiosMiembro, NuevosPermisos};
use super::puertos::*;
use super::{CambioDeEstado, CasosDeUso, DatosEmpresaNueva, ErrorEmpresas, PersonaNueva, Propietario};
use crate::dominio::{Empresa, ErrorDominio, EstadoEmpresa, EstadoMiembro, Miembro, TipoInvitacion};

#[derive(Debug, Default)]
struct Memoria {
    empresas: Mutex<Vec<Empresa>>,
    miembros: Mutex<Vec<Miembro>>,
    permisos: Mutex<Vec<(IdEmpresa, IdUsuario, Permiso)>>,
    perfiles: Mutex<Vec<(IdEmpresa, Perfil)>>,
    invitaciones: Mutex<Vec<(Invitacion, [u8; 32], bool)>>,
}

fn ahora() -> Timestamp {
    "2026-12-01T15:00:00Z".parse().unwrap()
}

#[async_trait]
impl RepositorioEmpresas<()> for Memoria {
    async fn crear_empresa(&self, _: &mut (), n: EmpresaNueva) -> Result<IdEmpresa, ErrorPersistencia> {
        let mut empresas = self.empresas.lock().unwrap();
        if empresas
            .iter()
            .any(|e| e.nombre.to_lowercase() == n.nombre.to_lowercase())
        {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "empresa_nombre_uk".into(),
            });
        }
        let id = IdEmpresa::nuevo(i64::try_from(empresas.len()).unwrap() + 1);
        empresas.push(Empresa {
            id,
            nombre: n.nombre,
            nit: n.nit,
            estado: n.estado,
            aprobada_por: n.aprobada_por,
            aprobada_en: n.aprobada_en,
            suspendida_en: None,
            motivo_suspension: None,
            creado_en: ahora(),
        });
        let mut perfiles = self.perfiles.lock().unwrap();
        perfiles.push((
            id,
            Perfil {
                id: 100 + id.valor(),
                nombre: "Confirmador".into(),
                descripcion: None,
                permisos: vec![Permiso::GestionarPedidos, Permiso::VerPedidos],
            },
        ));
        Ok(id)
    }
    async fn empresa(&self, _: &mut (), e: IdEmpresa) -> Result<Option<Empresa>, ErrorPersistencia> {
        Ok(self.empresas.lock().unwrap().iter().find(|x| x.id == e).cloned())
    }
    async fn guardar_empresa(&self, _: &mut (), e: &Empresa) -> Result<(), ErrorPersistencia> {
        let mut empresas = self.empresas.lock().unwrap();
        *empresas.iter_mut().find(|x| x.id == e.id).unwrap() = e.clone();
        Ok(())
    }
    async fn empresas_con_uso(&self, _: &mut ()) -> Result<Vec<EmpresaConUso>, ErrorPersistencia> {
        Ok(Vec::new())
    }
    async fn crear_miembro(&self, _: &mut (), m: &Miembro) -> Result<(), ErrorPersistencia> {
        let mut miembros = self.miembros.lock().unwrap();
        if miembros.iter().any(|x| {
            x.empresa == m.empresa && x.nombre_visible.to_lowercase() == m.nombre_visible.to_lowercase()
        }) {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "miembro_nombre_uk".into(),
            });
        }
        miembros.push(m.clone());
        Ok(())
    }
    async fn miembro(
        &self,
        _: &mut (),
        e: IdEmpresa,
        u: IdUsuario,
    ) -> Result<Option<Miembro>, ErrorPersistencia> {
        Ok(self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .find(|m| m.empresa == e && m.usuario == u)
            .cloned())
    }
    async fn guardar_miembro(&self, _: &mut (), m: &Miembro) -> Result<(), ErrorPersistencia> {
        let mut miembros = self.miembros.lock().unwrap();
        if m.es_propietario
            && miembros
                .iter()
                .any(|x| x.empresa == m.empresa && x.usuario != m.usuario && x.es_propietario)
        {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "miembro_un_propietario_uk".into(),
            });
        }
        *miembros
            .iter_mut()
            .find(|x| x.empresa == m.empresa && x.usuario == m.usuario)
            .unwrap() = m.clone();
        Ok(())
    }
    async fn miembros(
        &self,
        _: &mut (),
        e: IdEmpresa,
    ) -> Result<Vec<(Miembro, Vec<Permiso>)>, ErrorPersistencia> {
        let permisos = self.permisos.lock().unwrap();
        Ok(self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.empresa == e && m.estado != EstadoMiembro::Retirado)
            .map(|m| {
                (
                    m.clone(),
                    permisos
                        .iter()
                        .filter(|p| p.0 == e && p.1 == m.usuario)
                        .map(|p| p.2)
                        .collect(),
                )
            })
            .collect())
    }
    async fn administradores(&self, _: &mut (), e: IdEmpresa) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        Ok(self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.empresa == e && m.rol == Rol::Administrador && m.estado == EstadoMiembro::Activo)
            .map(|m| m.usuario)
            .collect())
    }
    async fn permisos(
        &self,
        _: &mut (),
        e: IdEmpresa,
        u: IdUsuario,
    ) -> Result<Vec<Permiso>, ErrorPersistencia> {
        Ok(self
            .permisos
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.0 == e && p.1 == u)
            .map(|p| p.2)
            .collect())
    }
    async fn reemplazar_permisos(
        &self,
        _: &mut (),
        e: IdEmpresa,
        u: IdUsuario,
        lista: &[Permiso],
        _: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        let mut permisos = self.permisos.lock().unwrap();
        permisos.retain(|p| !(p.0 == e && p.1 == u));
        permisos.extend(lista.iter().map(|p| (e, u, *p)));
        Ok(())
    }
    async fn otras_membresias(
        &self,
        _: &mut (),
        u: IdUsuario,
        excepto: IdEmpresa,
    ) -> Result<i64, ErrorPersistencia> {
        Ok(i64::try_from(
            self.miembros
                .lock()
                .unwrap()
                .iter()
                .filter(|m| m.usuario == u && m.empresa != excepto && m.estado != EstadoMiembro::Retirado)
                .count(),
        )
        .unwrap())
    }
    async fn actor(
        &self,
        _: &mut (),
        e: IdEmpresa,
        u: IdUsuario,
        _: Timestamp,
    ) -> Result<Option<ActorDeEmpresa>, ErrorPersistencia> {
        let activa = self
            .empresas
            .lock()
            .unwrap()
            .iter()
            .any(|x| x.id == e && x.estado == EstadoEmpresa::Activa);
        let permisos = self.permisos.lock().unwrap();
        Ok(self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .find(|m| m.empresa == e && m.usuario == u && m.estado == EstadoMiembro::Activo && activa)
            .map(|m| {
                ActorDeEmpresa::nuevo(
                    e,
                    u,
                    m.rol,
                    m.es_propietario,
                    permisos.iter().filter(|p| p.0 == e && p.1 == u).map(|p| p.2),
                )
            }))
    }
    async fn empresas_de(&self, _: &mut (), _: IdUsuario) -> Result<Vec<MiEmpresa>, ErrorPersistencia> {
        Ok(Vec::new())
    }
    async fn perfiles(&self, _: &mut (), e: IdEmpresa) -> Result<Vec<Perfil>, ErrorPersistencia> {
        Ok(self
            .perfiles
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.0 == e)
            .map(|p| p.1.clone())
            .collect())
    }
    async fn perfil(&self, _: &mut (), e: IdEmpresa, id: i64) -> Result<Option<Perfil>, ErrorPersistencia> {
        Ok(self
            .perfiles
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.0 == e && p.1.id == id)
            .map(|p| p.1.clone()))
    }
    async fn crear_perfil(&self, _: &mut (), e: IdEmpresa, p: &Perfil) -> Result<i64, ErrorPersistencia> {
        let mut perfiles = self.perfiles.lock().unwrap();
        let id = 500 + i64::try_from(perfiles.len()).unwrap();
        perfiles.push((e, Perfil { id, ..p.clone() }));
        Ok(id)
    }
    async fn guardar_perfil(&self, _: &mut (), _: IdEmpresa, _: &Perfil) -> Result<bool, ErrorPersistencia> {
        Ok(true)
    }
    async fn borrar_perfil(&self, _: &mut (), _: IdEmpresa, _: i64) -> Result<bool, ErrorPersistencia> {
        Ok(true)
    }
    async fn crear_invitacion(&self, _: &mut (), n: InvitacionNueva) -> Result<i64, ErrorPersistencia> {
        let mut invitaciones = self.invitaciones.lock().unwrap();
        let id = i64::try_from(invitaciones.len()).unwrap() + 1;
        invitaciones.push((
            Invitacion {
                id,
                empresa: n.empresa,
                tipo: n.tipo,
                rol: n.rol,
                perfil: n.perfil,
                nombre_sugerido: n.nombre_sugerido,
                usos: 0,
                creada_por: n.creada_por,
                creada_en: n.creada_en,
                expira_en: n.expira_en,
            },
            n.huella,
            false,
        ));
        Ok(id)
    }
    async fn invitaciones(
        &self,
        _: &mut (),
        e: IdEmpresa,
        _: Timestamp,
    ) -> Result<Vec<Invitacion>, ErrorPersistencia> {
        Ok(self
            .invitaciones
            .lock()
            .unwrap()
            .iter()
            .filter(|i| i.0.empresa == e && !i.2)
            .map(|i| i.0.clone())
            .collect())
    }
    async fn invitacion_por_huella(
        &self,
        _: &mut (),
        h: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<Invitacion>, ErrorPersistencia> {
        Ok(self
            .invitaciones
            .lock()
            .unwrap()
            .iter()
            .find(|i| {
                i.1 == h
                    && !i.2
                    && i.0.expira_en > ahora
                    && (i.0.tipo == TipoInvitacion::Abierta || i.0.usos == 0)
            })
            .map(|i| i.0.clone()))
    }
    async fn usar_invitacion(&self, _: &mut (), id: i64) -> Result<(), ErrorPersistencia> {
        self.invitaciones
            .lock()
            .unwrap()
            .iter_mut()
            .find(|i| i.0.id == id)
            .unwrap()
            .0
            .usos += 1;
        Ok(())
    }
    async fn revocar_invitacion(
        &self,
        _: &mut (),
        e: IdEmpresa,
        id: i64,
        _: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let mut invitaciones = self.invitaciones.lock().unwrap();
        Ok(invitaciones
            .iter_mut()
            .find(|i| i.0.empresa == e && i.0.id == id && !i.2)
            .map(|i| i.2 = true)
            .is_some())
    }
    async fn revocar_abierta(&self, _: &mut (), e: IdEmpresa, _: Timestamp) -> Result<(), ErrorPersistencia> {
        self.invitaciones
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|i| i.0.empresa == e && i.0.tipo == TipoInvitacion::Abierta)
            .for_each(|i| i.2 = true);
        Ok(())
    }
}

/// Las empresas por las que reaccionaron los demás módulos (en producción, `envios` siembra).
#[derive(Debug, Default)]
struct Reacciones {
    /// Cada empresa creada y si se pidieron los ejemplos.
    creadas: Mutex<Vec<(IdEmpresa, bool)>>,
}

#[async_trait]
impl AlCrearEmpresa<()> for Reacciones {
    async fn empresa_creada(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        con_ejemplos: bool,
    ) -> Result<(), ErrorPersistencia> {
        self.creadas.lock().unwrap().push((empresa, con_ejemplos));
        Ok(())
    }
}

struct Escenario {
    casos: CasosDeUso<()>,
    memoria: Arc<Memoria>,
    reacciones: Arc<Reacciones>,
    cuentas: Arc<CuentasEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
    auditoria: Arc<AuditoriaEnMemoria>,
    empresa: IdEmpresa,
    propietario: ActorDeEmpresa,
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn sesion(id: i64, nombre: &str) -> SesionActiva {
    SesionActiva {
        sesion: 1,
        usuario: IdUsuario::nuevo(id),
        nombre: nombre.into(),
        es_superadministrador: id == 1,
    }
}

fn persona(usuario: &str, nombre: &str) -> PersonaNueva {
    PersonaNueva {
        usuario: usuario.into(),
        nombre: nombre.into(),
        contrasena: "clave.Prueba1".into(),
    }
}

/// Una empresa activa con su propietaria (cuenta 2, «Dueña»). La cuenta 3 no es de la empresa y la 4
/// es de un superadministrador.
async fn escenario() -> Escenario {
    let memoria = Arc::new(Memoria::default());
    let cuentas = Arc::new(
        CuentasEnMemoria::default()
            .con(2, "duena", "Dueña")
            .con(3, "otra", "Otra Persona")
            .con_superadministrador(4, "soporte", "Soporte"),
    );
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let reacciones = Arc::new(Reacciones::default());
    let casos = CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        repositorio: memoria.clone(),
        cuentas: cuentas.clone(),
        auditoria: auditoria.clone(),
        avisos: notificaciones.clone(),
        eventos: notificaciones.clone(),
        al_crear: reacciones.clone(),
        reloj: Arc::new(RelojFijo(ahora())),
    };
    let (empresa, _) = casos
        .crear_empresa(
            Some(&sesion(1, "Soporte")),
            DatosEmpresaNueva {
                nombre: "Logística Notiasis".into(),
                nit: Some("900.123.456-7".into()),
                propietario: Propietario::Existente {
                    usuario: "duena".into(),
                },
                con_ejemplos: true,
            },
            Some(ip()),
        )
        .await
        .unwrap();
    let propietario = casos
        .resolver_actor(&sesion(2, "Dueña"), empresa)
        .await
        .unwrap()
        .unwrap();
    Escenario {
        casos,
        memoria,
        reacciones,
        cuentas,
        notificaciones,
        auditoria,
        empresa,
        propietario,
    }
}

impl Escenario {
    async fn invitar(&self, tipo: TipoInvitacion, perfil: Option<i64>) -> String {
        self.casos
            .crear_invitacion(&self.propietario, tipo, Rol::Confirmador, perfil, None, ip())
            .await
            .unwrap()
            .codigo
    }

    fn miembro(&self, usuario: i64) -> Miembro {
        self.memoria
            .miembros
            .lock()
            .unwrap()
            .iter()
            .find(|m| m.usuario == IdUsuario::nuevo(usuario))
            .cloned()
            .unwrap()
    }
}

#[tokio::test]
async fn crear_una_empresa_la_deja_activa_con_su_propietaria() {
    let e = escenario().await;
    let propietaria = e.miembro(2);
    assert!(
        propietaria.es_propietario
            && propietaria.rol == Rol::Administrador
            && propietaria.estado == EstadoMiembro::Activo
    );
    let empresa = e.memoria.empresas.lock().unwrap()[0].clone();
    assert_eq!(empresa.estado, EstadoEmpresa::Activa);
    assert_eq!(empresa.nit.as_deref(), Some("900123456-7"));
    assert_eq!(empresa.aprobada_por, Some(IdUsuario::nuevo(1)));
    assert_eq!(e.auditoria.acciones()[0], "empresa.creada");
    assert_eq!(
        *e.reacciones.creadas.lock().unwrap(),
        [(e.empresa, true)],
        "los demás módulos reaccionan, con los ejemplos que se pidieron"
    );

    let crear = |nombre: &str, usuario: &str| DatosEmpresaNueva {
        nombre: nombre.into(),
        nit: None,
        propietario: Propietario::Existente {
            usuario: usuario.into(),
        },
        con_ejemplos: false,
    };
    let superadmin = sesion(1, "Soporte");
    assert!(matches!(
        e.casos
            .crear_empresa(Some(&superadmin), crear(" ", "otra"), Some(ip()))
            .await,
        Err(ErrorEmpresas::Datos(_))
    ));
    assert!(matches!(
        e.casos
            .crear_empresa(Some(&superadmin), crear("Logística Notiasis", "otra"), Some(ip()))
            .await,
        Err(ErrorEmpresas::NombreEmpresaRepetido)
    ));
    assert!(matches!(
        e.casos
            .crear_empresa(Some(&superadmin), crear("Otra Tienda", "nadie"), Some(ip()))
            .await,
        Err(ErrorEmpresas::Datos(_))
    ));
    assert_eq!(
        e.reacciones.creadas.lock().unwrap().len(),
        1,
        "sin empresa no hay reacción"
    );
}

#[tokio::test]
async fn inhabilitar_pide_motivo_y_habilitar_devuelve_el_acceso() {
    let e = escenario().await;
    let superadmin = sesion(1, "Soporte");
    let inhabilitar = |motivo: &str| CambioDeEstado::Suspender {
        motivo: motivo.into(),
    };
    assert!(matches!(
        e.casos
            .cambiar_estado_empresa(&superadmin, e.empresa, inhabilitar(" "), ip())
            .await,
        Err(ErrorEmpresas::Datos(_))
    ));
    e.casos
        .cambiar_estado_empresa(&superadmin, e.empresa, inhabilitar("Falta de pago"), ip())
        .await
        .unwrap();
    assert!(
        e.casos
            .resolver_actor(&sesion(2, "Dueña"), e.empresa)
            .await
            .unwrap()
            .is_none()
    );
    e.casos
        .cambiar_estado_empresa(&superadmin, e.empresa, CambioDeEstado::Reactivar, ip())
        .await
        .unwrap();
    assert!(
        e.casos
            .resolver_actor(&sesion(2, "Dueña"), e.empresa)
            .await
            .unwrap()
            .is_some()
    );
    let acciones = e.auditoria.acciones();
    assert!(acciones.ends_with(&["empresa.suspendida", "empresa.reactivada"]));
}

#[tokio::test]
async fn la_invitacion_personal_deja_a_la_persona_activa_con_su_perfil_y_sirve_una_vez() {
    let e = escenario().await;
    let perfil = e.memoria.perfiles.lock().unwrap()[0].1.id;
    let codigo = e.invitar(TipoInvitacion::Personal, Some(perfil)).await;

    let publica = e.casos.consultar_invitacion(&codigo).await.unwrap();
    assert_eq!(publica.empresa, "Logística Notiasis");
    let (empresa, estado) = e
        .casos
        .aceptar_invitacion(&codigo, None, Some(persona("luisa", "Luisa Gómez")), None, ip())
        .await
        .unwrap();
    assert_eq!((empresa, estado), (e.empresa, EstadoMiembro::Activo));
    let luisa = e
        .cuentas
        .buscar_por_usuario(&mut (), "luisa")
        .await
        .unwrap()
        .unwrap();
    let actor = e
        .casos
        .resolver_actor(&sesion(luisa.id.valor(), "Luisa Gómez"), e.empresa)
        .await
        .unwrap()
        .unwrap();
    assert!(actor.puede(Permiso::GestionarPedidos) && !actor.puede(Permiso::VerValores));

    assert!(matches!(
        e.casos
            .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
            .await,
        Err(ErrorEmpresas::InvitacionInvalida)
    ));
}

#[tokio::test]
async fn con_el_enlace_abierto_la_persona_queda_pendiente_y_se_avisa_a_los_administradores() {
    let e = escenario().await;
    let codigo = e.invitar(TipoInvitacion::Abierta, None).await;
    let (_, estado) = e
        .casos
        .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
        .await
        .unwrap();
    assert_eq!(estado, EstadoMiembro::Pendiente);
    assert!(
        e.casos
            .resolver_actor(&sesion(3, "Otra Persona"), e.empresa)
            .await
            .unwrap()
            .is_none(),
        "pendiente no entra"
    );
    let aviso = e
        .notificaciones
        .avisos()
        .into_iter()
        .find(|a| a.tipo == TipoAviso::MiembroPendiente)
        .unwrap();
    assert_eq!(aviso.destinatarios, [IdUsuario::nuevo(2)]);

    assert!(matches!(
        e.casos
            .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
            .await,
        Err(ErrorEmpresas::YaEsMiembro)
    ));
    // El enlace abierto sirve para varias personas.
    e.casos
        .aceptar_invitacion(&codigo, None, Some(persona("pedro", "Pedro")), None, ip())
        .await
        .unwrap();
}

#[tokio::test]
async fn un_confirmador_no_administra_y_nadie_se_cambia_a_si_mismo() {
    let e = escenario().await;
    let codigo = e.invitar(TipoInvitacion::Personal, None).await;
    e.casos
        .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
        .await
        .unwrap();
    let confirmador = e
        .casos
        .resolver_actor(&sesion(3, "Otra Persona"), e.empresa)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        e.casos.miembros(&confirmador).await,
        Err(ErrorEmpresas::SinPermiso)
    ));
    assert!(matches!(
        e.casos
            .crear_invitacion(
                &confirmador,
                TipoInvitacion::Abierta,
                Rol::Confirmador,
                None,
                None,
                ip()
            )
            .await,
        Err(ErrorEmpresas::SinPermiso)
    ));

    let quitarse = CambiosMiembro {
        rol: Some(Rol::Confirmador),
        ..Default::default()
    };
    assert!(matches!(
        e.casos
            .actualizar_miembro(&e.propietario, IdUsuario::nuevo(2), quitarse, ip())
            .await,
        Err(ErrorEmpresas::Dominio(ErrorDominio::Transicion(_)))
    ));
    // Otro administrador tampoco puede tocar al propietario.
    e.casos
        .actualizar_miembro(
            &e.propietario,
            IdUsuario::nuevo(3),
            CambiosMiembro {
                rol: Some(Rol::Administrador),
                ..Default::default()
            },
            ip(),
        )
        .await
        .unwrap();
    let admin = e
        .casos
        .resolver_actor(&sesion(3, "Otra Persona"), e.empresa)
        .await
        .unwrap()
        .unwrap();
    let bloquear = CambiosMiembro {
        accion: Some(AccionMiembro::Bloquear),
        ..Default::default()
    };
    assert!(matches!(
        e.casos
            .actualizar_miembro(&admin, IdUsuario::nuevo(2), bloquear, ip())
            .await,
        Err(ErrorEmpresas::Dominio(ErrorDominio::Propietario))
    ));
}

#[tokio::test]
async fn aprobar_y_asignar_un_perfil_reemplaza_los_permisos() {
    let e = escenario().await;
    let codigo = e.invitar(TipoInvitacion::Abierta, None).await;
    e.casos
        .aceptar_invitacion(
            &codigo,
            Some(&sesion(3, "Otra Persona")),
            None,
            Some("Otra".into()),
            ip(),
        )
        .await
        .unwrap();
    let aprobar = CambiosMiembro {
        accion: Some(AccionMiembro::Aprobar),
        ..Default::default()
    };
    e.casos
        .actualizar_miembro(&e.propietario, IdUsuario::nuevo(3), aprobar, ip())
        .await
        .unwrap();
    assert_eq!(e.miembro(3).nombre_visible, "Otra");

    e.casos
        .asignar_permisos(
            &e.propietario,
            IdUsuario::nuevo(3),
            NuevosPermisos::Lista(vec![Permiso::VerValores]),
            ip(),
        )
        .await
        .unwrap();
    let perfil = e.memoria.perfiles.lock().unwrap()[0].1.id;
    let permisos = e
        .casos
        .asignar_permisos(
            &e.propietario,
            IdUsuario::nuevo(3),
            NuevosPermisos::Perfil(perfil),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(permisos, [Permiso::GestionarPedidos, Permiso::VerPedidos]);
    assert!(e.auditoria.acciones().contains(&"miembro.permisos_cambiados"));
}

#[tokio::test]
async fn transferir_la_propiedad_exige_ser_propietario_y_un_destino_activo() {
    let e = escenario().await;
    let codigo = e.invitar(TipoInvitacion::Personal, None).await;
    e.casos
        .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
        .await
        .unwrap();
    let otra = e
        .casos
        .resolver_actor(&sesion(3, "Otra Persona"), e.empresa)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        e.casos
            .transferir_propiedad(&otra, IdUsuario::nuevo(2), ip())
            .await,
        Err(ErrorEmpresas::SoloPropietario)
    ));

    e.casos
        .transferir_propiedad(&e.propietario, IdUsuario::nuevo(3), ip())
        .await
        .unwrap();
    assert!(e.miembro(3).es_propietario && e.miembro(3).rol == Rol::Administrador);
    assert!(!e.miembro(2).es_propietario && e.miembro(2).rol == Rol::Administrador);
    // Ahora la anterior propietaria puede salir; la nueva no.
    e.casos.salir(&sesion(2, "Dueña"), e.empresa, ip()).await.unwrap();
    assert!(matches!(
        e.casos.salir(&sesion(3, "Otra Persona"), e.empresa, ip()).await,
        Err(ErrorEmpresas::Dominio(ErrorDominio::Propietario))
    ));
}

#[tokio::test]
async fn el_enlace_de_acceso_respeta_las_reglas_entre_empresas() {
    let e = escenario().await;
    let codigo = e.invitar(TipoInvitacion::Personal, None).await;
    e.casos
        .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
        .await
        .unwrap();
    let enlace = e
        .casos
        .enlace_de_acceso(&e.propietario, IdUsuario::nuevo(3), ip())
        .await
        .unwrap();
    assert_eq!(
        enlace.proposito,
        Proposito::Recuperacion,
        "la cuenta ya tiene contraseña y solo trabaja aquí"
    );

    // Si también trabaja con otra empresa, no se le puede restablecer desde esta.
    let en_otra = Miembro {
        empresa: IdEmpresa::nuevo(99),
        ..e.miembro(3)
    };
    e.memoria.miembros.lock().unwrap().push(en_otra);
    assert!(matches!(
        e.casos
            .enlace_de_acceso(&e.propietario, IdUsuario::nuevo(3), ip())
            .await,
        Err(ErrorEmpresas::EnlaceNoPermitido(_))
    ));
}

#[tokio::test]
async fn una_invitacion_revocada_no_sirve() {
    let e = escenario().await;
    let primera = e.invitar(TipoInvitacion::Abierta, None).await;
    let segunda = e.invitar(TipoInvitacion::Abierta, None).await;
    assert!(
        matches!(
            e.casos.consultar_invitacion(&primera).await,
            Err(ErrorEmpresas::InvitacionInvalida)
        ),
        "crear otra revoca la anterior"
    );
    let id = e.casos.invitaciones(&e.propietario).await.unwrap()[0].id;
    e.casos
        .revocar_invitacion(&e.propietario, id, ip())
        .await
        .unwrap();
    assert!(matches!(
        e.casos.consultar_invitacion(&segunda).await,
        Err(ErrorEmpresas::InvitacionInvalida)
    ));
}

#[tokio::test]
async fn nadie_genera_el_enlace_del_propietario_ni_el_de_un_superadministrador() {
    let e = escenario().await;
    // Otra Persona (3) entra como administradora y Soporte (4, superadministrador) como confirmador.
    let codigo = e
        .casos
        .crear_invitacion(
            &e.propietario,
            TipoInvitacion::Personal,
            Rol::Administrador,
            None,
            None,
            ip(),
        )
        .await
        .unwrap()
        .codigo;
    e.casos
        .aceptar_invitacion(&codigo, Some(&sesion(3, "Otra Persona")), None, None, ip())
        .await
        .unwrap();
    let codigo = e.invitar(TipoInvitacion::Personal, None).await;
    e.casos
        .aceptar_invitacion(&codigo, Some(&sesion(4, "Soporte")), None, None, ip())
        .await
        .unwrap();
    let administradora = e
        .casos
        .resolver_actor(&sesion(3, "Otra Persona"), e.empresa)
        .await
        .unwrap()
        .unwrap();

    // Con el enlace, la administradora se quedaría con la cuenta de la dueña o la de soporte.
    for (quien, destino) in [(&administradora, 2), (&administradora, 4), (&e.propietario, 4)] {
        assert!(
            matches!(
                e.casos
                    .enlace_de_acceso(quien, IdUsuario::nuevo(destino), ip())
                    .await,
                Err(ErrorEmpresas::EnlaceNoPermitido(_))
            ),
            "destino {destino}"
        );
    }
    assert!(e.cuentas.enlaces().is_empty());
}

#[tokio::test]
async fn sin_ser_superadministrador_no_se_usa_la_plataforma() {
    let e = escenario().await;
    let duena = sesion(2, "Dueña");
    assert!(matches!(
        e.casos.empresas_de_la_plataforma(&duena).await,
        Err(ErrorEmpresas::SinPermiso)
    ));
    assert!(matches!(
        e.casos
            .cambiar_estado_empresa(&duena, e.empresa, CambioDeEstado::Cerrar, ip())
            .await,
        Err(ErrorEmpresas::SinPermiso)
    ));
    let datos = DatosEmpresaNueva {
        nombre: "Otra Tienda".into(),
        nit: None,
        propietario: Propietario::Existente {
            usuario: "otra".into(),
        },
        con_ejemplos: true,
    };
    assert!(matches!(
        e.casos.crear_empresa(Some(&duena), datos, Some(ip())).await,
        Err(ErrorEmpresas::SinPermiso)
    ));
}
