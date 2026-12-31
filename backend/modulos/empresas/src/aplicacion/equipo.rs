//! El equipo: miembros (EMP-10), aprobar, bloquear y reactivar (EMP-11), rol (EMP-12), nombre
//! visible (EMP-16), permisos y perfiles (EMP-13, EMP-14) y el enlace de acceso (IDN-07).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use identidad::api::{CuentaPublica, EnlaceGenerado, Proposito};
use nucleo::{Alcance, IdUsuario};
use serde_json::json;

use super::{CasosDeUso, ErrorEmpresas, MODULO};
use crate::dominio::{ErrorDominio, EstadoMiembro, Miembro, nombre_visible};

/// Un miembro con su cuenta y permisos, para la pantalla de equipo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MiembroDetalle {
    pub(crate) miembro: Miembro,
    pub(crate) permisos: Vec<Permiso>,
    pub(crate) cuenta: Option<CuentaPublica>,
}

/// Qué hacer con el estado de un miembro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccionMiembro {
    Aprobar,
    Bloquear,
    Reactivar,
}

/// Cambios a un miembro (lo que llegue; lo demás queda igual).
#[derive(Debug, Clone, Default)]
pub(crate) struct CambiosMiembro {
    pub(crate) accion: Option<AccionMiembro>,
    pub(crate) rol: Option<Rol>,
    pub(crate) nombre_visible: Option<String>,
}

/// Permisos nuevos: una lista o los de un perfil.
#[derive(Debug, Clone)]
pub(crate) enum NuevosPermisos {
    Lista(Vec<Permiso>),
    Perfil(i64),
}

impl<C: Send> CasosDeUso<C> {
    async fn miembro_vigente(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        usuario: IdUsuario,
    ) -> Result<Miembro, ErrorEmpresas> {
        self.repositorio
            .miembro(c, actor.empresa, usuario)
            .await?
            .filter(|m| m.estado != EstadoMiembro::Retirado)
            .ok_or(ErrorEmpresas::MiembroNoEncontrado)
    }

    /// EMP-10 · Los miembros de la empresa, pendientes primero (administradores).
    pub(crate) async fn miembros(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<MiembroDetalle>, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let miembros = self.repositorio.miembros(&mut c, actor.empresa).await?;
        let ids: Vec<IdUsuario> = miembros.iter().map(|(m, _)| m.usuario).collect();
        let cuentas = self.cuentas.buscar_varias(&mut c, &ids).await?;
        self.transacciones.confirmar(c).await?;
        Ok(miembros
            .into_iter()
            .map(|(miembro, permisos)| MiembroDetalle {
                cuenta: cuentas.iter().find(|x| x.id == miembro.usuario).cloned(),
                miembro,
                permisos,
            })
            .collect())
    }

    /// EMP-11, EMP-12 y EMP-16 · Aprobar, bloquear o reactivar; cambiar el rol o el nombre visible.
    /// Nadie se cambia a sí mismo el rol ni el estado (no se puede dejar fuera por error). A quien se
    /// bloquea se le cierran todas sus sesiones, en la misma transacción.
    pub(crate) async fn actualizar_miembro(
        &self,
        actor: &ActorDeEmpresa,
        usuario: IdUsuario,
        cambios: CambiosMiembro,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        if usuario == actor.usuario && (cambios.accion.is_some() || cambios.rol.is_some()) {
            return Err(ErrorDominio::Transicion("No puedes cambiar tu propio rol ni tu estado.").into());
        }
        let nombre = cambios
            .nombre_visible
            .as_deref()
            .map(nombre_visible)
            .transpose()
            .map_err(ErrorEmpresas::de_campo)?;
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut miembro = self.miembro_vigente(&mut c, actor, usuario).await?;
        let antes = miembro.clone();
        let mut acciones = Vec::new();
        if let Some(accion) = cambios.accion {
            acciones.push(match accion {
                AccionMiembro::Aprobar => {
                    miembro.aprobar(actor.usuario, ahora)?;
                    "miembro.aprobado"
                }
                AccionMiembro::Bloquear => {
                    miembro.bloquear()?;
                    "miembro.bloqueado"
                }
                AccionMiembro::Reactivar => {
                    miembro.reactivar(actor.usuario, ahora)?;
                    "miembro.reactivado"
                }
            });
        }
        if let Some(rol) = cambios.rol
            && rol != miembro.rol
        {
            miembro.cambiar_rol(rol)?;
            acciones.push("miembro.rol_cambiado");
        }
        if let Some(nombre) = nombre
            && nombre != miembro.nombre_visible
        {
            miembro.nombre_visible = nombre;
            acciones.push("miembro.nombre_cambiado");
        }
        if acciones.is_empty() {
            return Ok(());
        }
        self.repositorio.guardar_miembro(&mut c, &miembro).await?;
        if cambios.accion == Some(AccionMiembro::Bloquear) {
            self.cuentas.cerrar_sesiones(&mut c, usuario).await?;
        }
        for accion in acciones {
            self.auditar(
                &mut c,
                EntradaAuditoria::nueva(MODULO, accion, "miembro", usuario)
                    .en_empresa(actor.empresa)
                    .por(actor.usuario)
                    .desde(ip)
                    .antes(json!({ "estado": antes.estado.clave(), "rol": antes.rol.clave(), "nombre_visible": antes.nombre_visible }))
                    .despues(json!({ "estado": miembro.estado.clave(), "rol": miembro.rol.clave(), "nombre_visible": miembro.nombre_visible })),
            )
            .await?;
        }
        self.avisar_cambio(&mut c, Some(actor.empresa), "miembros")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// EMP-13 y EMP-14 · Reemplazar los permisos de un miembro por una lista o por los de un perfil.
    pub(crate) async fn asignar_permisos(
        &self,
        actor: &ActorDeEmpresa,
        usuario: IdUsuario,
        nuevos: NuevosPermisos,
        ip: IpAddr,
    ) -> Result<Vec<Permiso>, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        self.miembro_vigente(&mut c, actor, usuario).await?;
        let mut permisos = match nuevos {
            NuevosPermisos::Lista(lista) => lista,
            NuevosPermisos::Perfil(id) => {
                self.repositorio
                    .perfil(&mut c, actor.empresa, id)
                    .await?
                    .ok_or(ErrorEmpresas::PerfilNoEncontrado)?
                    .permisos
            }
        };
        permisos.sort();
        permisos.dedup();
        let antes = self.repositorio.permisos(&mut c, actor.empresa, usuario).await?;
        self.repositorio
            .reemplazar_permisos(&mut c, actor.empresa, usuario, &permisos, actor.usuario)
            .await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "miembro.permisos_cambiados", "miembro", usuario)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(json!(antes))
                .despues(json!(permisos)),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "miembros")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(permisos)
    }

    /// IDN-07 · Enlace de acceso para un miembro: de activación si su cuenta aún no tiene
    /// contraseña; de restablecimiento solo si la cuenta no trabaja con otra empresa (plan §4.6).
    /// Nunca para el propietario ni para un superadministrador: con el enlace, un administrador se
    /// quedaría con esas cuentas. Sus enlaces los genera soporte con `notiasis enlace-acceso`.
    pub(crate) async fn enlace_de_acceso(
        &self,
        actor: &ActorDeEmpresa,
        usuario: IdUsuario,
        ip: IpAddr,
    ) -> Result<EnlaceGenerado, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        // Lectura acotada en modo plataforma: ¿la cuenta es miembro de otras empresas?
        let mut plataforma = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let otras = self
            .repositorio
            .otras_membresias(&mut plataforma, usuario, actor.empresa)
            .await?;
        self.transacciones.confirmar(plataforma).await?;

        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let miembro = self.miembro_vigente(&mut c, actor, usuario).await?;
        let cuenta = self
            .cuentas
            .buscar(&mut c, usuario)
            .await?
            .ok_or(ErrorEmpresas::MiembroNoEncontrado)?;
        if miembro.es_propietario || cuenta.es_superadministrador {
            return Err(ErrorEmpresas::EnlaceNoPermitido(
                "El enlace del propietario (o de alguien de la plataforma) solo lo genera soporte.",
            ));
        }
        let proposito = if cuenta.tiene_contrasena {
            if otras > 0 {
                return Err(ErrorEmpresas::EnlaceNoPermitido(
                    "Esa persona también trabaja con otra empresa: su enlace lo genera soporte.",
                ));
            }
            Proposito::Recuperacion
        } else {
            Proposito::Activacion
        };
        let enlace = self
            .cuentas
            .generar_enlace(&mut c, usuario, proposito, Some(actor.usuario))
            .await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "cuenta.enlace_generado", "miembro", usuario)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .despues(json!({ "proposito": proposito })),
        )
        .await?;
        self.transacciones.confirmar(c).await?;
        Ok(enlace)
    }
}
