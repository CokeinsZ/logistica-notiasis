//! Invitaciones: crear, listar y revocar (EMP-07, EMP-08, administradores); y consultarlas y
//! aceptarlas desde el enlace (EMP-07, EMP-09), en modo plataforma acotado (ADR 0012): primero se
//! valida el código y después solo se toca la empresa de ese código.

use std::fmt;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Rol, SesionActiva};
use identidad::api::DatosCuentaNueva;
use jiff::Timestamp;
use notificaciones::api::{AvisoNuevo, TipoAviso};
use nucleo::{Alcance, ErrorDeCampo, IdEmpresa};
use plataforma::seguridad;
use serde_json::json;

use super::puertos::{Invitacion, InvitacionNueva};
use super::{CasosDeUso, ErrorEmpresas, MODULO, recortar_nombre};
use crate::dominio::{
    EstadoEmpresa, EstadoMiembro, Miembro, TipoInvitacion, VIGENCIA_ABIERTA, VIGENCIA_PERSONAL,
    nombre_visible,
};

/// Datos de una cuenta nueva (para quien llega sin sesión).
#[derive(Clone)]
pub(crate) struct PersonaNueva {
    pub(crate) usuario: String,
    pub(crate) nombre: String,
    pub(crate) contrasena: String,
}

impl fmt::Debug for PersonaNueva {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersonaNueva")
            .field("usuario", &self.usuario)
            .field("nombre", &self.nombre)
            .finish_non_exhaustive()
    }
}

/// Una invitación recién creada: el código solo se entrega esta vez.
pub(crate) struct InvitacionCreada {
    pub(crate) invitacion: Invitacion,
    pub(crate) codigo: String,
}

impl fmt::Debug for InvitacionCreada {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvitacionCreada")
            .field("invitacion", &self.invitacion)
            .finish_non_exhaustive()
    }
}

/// Lo que ve quien abre el enlace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InvitacionPublica {
    pub(crate) empresa: String,
    pub(crate) tipo: TipoInvitacion,
    pub(crate) nombre_sugerido: Option<String>,
}

impl<C: Send> CasosDeUso<C> {
    /// Invitaciones vigentes de la empresa.
    pub(crate) async fn invitaciones(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<Invitacion>, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let invitaciones = self
            .repositorio
            .invitaciones(&mut c, actor.empresa, self.reloj.ahora())
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(invitaciones)
    }

    /// EMP-07 y EMP-08 · Crear una invitación personal (rol y perfil; un uso; 7 días) o el enlace
    /// abierto de la empresa (quien lo usa queda pendiente; 30 días; reemplaza al anterior).
    pub(crate) async fn crear_invitacion(
        &self,
        actor: &ActorDeEmpresa,
        tipo: TipoInvitacion,
        rol: Rol,
        perfil: Option<i64>,
        nombre_sugerido: Option<String>,
        ip: IpAddr,
    ) -> Result<InvitacionCreada, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let nombre_sugerido = nombre_sugerido
            .filter(|n| !n.trim().is_empty())
            .map(|n| nombre_visible(&n))
            .transpose()
            .map_err(|e| ErrorEmpresas::de_campo(ErrorDeCampo::nuevo("nombre_sugerido", e.mensaje)))?;
        let (rol, perfil, vigencia) = match tipo {
            TipoInvitacion::Personal => (rol, perfil, VIGENCIA_PERSONAL),
            // Por el enlace abierto todos entran pendientes, como confirmadores sin permisos.
            TipoInvitacion::Abierta => (Rol::Confirmador, None, VIGENCIA_ABIERTA),
        };
        let ahora = self.reloj.ahora();
        let token = seguridad::token_nuevo()
            .map_err(|e| ErrorEmpresas::Persistencia(nucleo::ErrorPersistencia::Otro(e.to_string())))?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if let Some(perfil) = perfil {
            self.repositorio
                .perfil(&mut c, actor.empresa, perfil)
                .await?
                .ok_or(ErrorEmpresas::PerfilNoEncontrado)?;
        }
        if tipo == TipoInvitacion::Abierta {
            self.repositorio
                .revocar_abierta(&mut c, actor.empresa, ahora)
                .await?;
        }
        let nueva = InvitacionNueva {
            empresa: actor.empresa,
            tipo,
            huella: token.huella,
            rol,
            perfil,
            nombre_sugerido: nombre_sugerido.clone(),
            creada_por: actor.usuario,
            creada_en: ahora,
            expira_en: ahora + vigencia,
        };
        let id = self.repositorio.crear_invitacion(&mut c, nueva).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "invitacion.creada", "invitacion", id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .despues(json!({ "tipo": tipo.clave(), "rol": rol.clave(), "perfil": perfil, "nombre_sugerido": nombre_sugerido })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "invitaciones")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(InvitacionCreada {
            invitacion: Invitacion {
                id,
                empresa: actor.empresa,
                tipo,
                rol,
                perfil,
                nombre_sugerido,
                usos: 0,
                creada_por: actor.usuario,
                creada_en: ahora,
                expira_en: ahora + vigencia,
            },
            codigo: token.valor,
        })
    }

    /// Revocar una invitación vigente.
    pub(crate) async fn revocar_invitacion(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if !self
            .repositorio
            .revocar_invitacion(&mut c, actor.empresa, id, self.reloj.ahora())
            .await?
        {
            return Err(ErrorEmpresas::InvitacionInvalida);
        }
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "invitacion.revocada", "invitacion", id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "invitaciones")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// Valida un código: invitación vigente de una empresa activa (modo plataforma).
    async fn invitacion_valida(
        &self,
        c: &mut C,
        codigo: &str,
        ahora: Timestamp,
    ) -> Result<(Invitacion, String), ErrorEmpresas> {
        if !seguridad::parece_token(codigo) {
            return Err(ErrorEmpresas::InvitacionInvalida);
        }
        let invitacion = self
            .repositorio
            .invitacion_por_huella(c, seguridad::huella(codigo), ahora)
            .await?
            .ok_or(ErrorEmpresas::InvitacionInvalida)?;
        let empresa = self
            .repositorio
            .empresa(c, invitacion.empresa)
            .await?
            .filter(|e| e.estado == EstadoEmpresa::Activa)
            .ok_or(ErrorEmpresas::InvitacionInvalida)?;
        Ok((invitacion, empresa.nombre))
    }

    /// Lo que ve quien abre el enlace de una invitación (no la gasta).
    pub(crate) async fn consultar_invitacion(
        &self,
        codigo: &str,
    ) -> Result<InvitacionPublica, ErrorEmpresas> {
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let (invitacion, empresa) = self.invitacion_valida(&mut c, codigo, self.reloj.ahora()).await?;
        self.transacciones.confirmar(c).await?;
        Ok(InvitacionPublica {
            empresa,
            tipo: invitacion.tipo,
            nombre_sugerido: invitacion.nombre_sugerido,
        })
    }

    /// EMP-07 y EMP-09 · Aceptar una invitación con la sesión abierta o con una cuenta nueva. Con la
    /// personal, la persona queda activa con su rol y los permisos del perfil; con el enlace abierto,
    /// queda pendiente y los administradores reciben un aviso.
    pub(crate) async fn aceptar_invitacion(
        &self,
        codigo: &str,
        sesion: Option<&SesionActiva>,
        persona: Option<PersonaNueva>,
        nombre_elegido: Option<String>,
        ip: IpAddr,
    ) -> Result<(IdEmpresa, EstadoMiembro), ErrorEmpresas> {
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let (invitacion, nombre_empresa) = self.invitacion_valida(&mut c, codigo, ahora).await?;
        let empresa = invitacion.empresa;

        let (usuario, nombre_persona) = match (sesion, persona) {
            (Some(sesion), _) => (sesion.usuario, sesion.nombre.clone()),
            (None, Some(persona)) => {
                let id = self
                    .cuentas
                    .crear(
                        &mut c,
                        DatosCuentaNueva {
                            usuario: persona.usuario,
                            nombre: persona.nombre.clone(),
                            contrasena: Some(persona.contrasena),
                        },
                    )
                    .await?;
                (id, persona.nombre)
            }
            (None, None) => {
                return Err(ErrorEmpresas::de_campo(ErrorDeCampo::nuevo(
                    "persona",
                    "Escribe tus datos o entra con tu cuenta.",
                )));
            }
        };
        let nombre = nombre_elegido
            .filter(|n| !n.trim().is_empty())
            .or_else(|| invitacion.nombre_sugerido.clone())
            .unwrap_or_else(|| recortar_nombre(&nombre_persona));
        let nombre = nombre_visible(&nombre).map_err(ErrorEmpresas::de_campo)?;

        let existente = self.repositorio.miembro(&mut c, empresa, usuario).await?;
        if existente
            .as_ref()
            .is_some_and(|m| m.estado != EstadoMiembro::Retirado)
        {
            return Err(ErrorEmpresas::YaEsMiembro);
        }
        let personal = invitacion.tipo == TipoInvitacion::Personal;
        let miembro = Miembro {
            empresa,
            usuario,
            nombre_visible: nombre.clone(),
            rol: invitacion.rol,
            estado: if personal {
                EstadoMiembro::Activo
            } else {
                EstadoMiembro::Pendiente
            },
            es_propietario: false,
            invitado_por: Some(invitacion.creada_por),
            aprobado_por: personal.then_some(invitacion.creada_por),
            aprobado_en: personal.then_some(ahora),
            ultimo_acceso_en: None,
            creado_en: existente.as_ref().map_or(ahora, |m| m.creado_en),
        };
        if existente.is_some() {
            self.repositorio.guardar_miembro(&mut c, &miembro).await?;
        } else {
            self.repositorio.crear_miembro(&mut c, &miembro).await?;
        }
        let permisos = match (personal, invitacion.perfil) {
            (true, Some(perfil)) => self
                .repositorio
                .perfil(&mut c, empresa, perfil)
                .await?
                .map(|p| p.permisos)
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        self.repositorio
            .reemplazar_permisos(&mut c, empresa, usuario, &permisos, invitacion.creada_por)
            .await?;
        self.repositorio.usar_invitacion(&mut c, invitacion.id).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "miembro.unido", "miembro", usuario)
                .en_empresa(empresa)
                .por(usuario)
                .desde(ip)
                .despues(json!({
                    "invitacion": invitacion.id,
                    "tipo": invitacion.tipo.clave(),
                    "estado": miembro.estado.clave(),
                    "rol": miembro.rol.clave(),
                    "permisos": permisos,
                })),
        )
        .await?;
        if !personal {
            let administradores = self.repositorio.administradores(&mut c, empresa).await?;
            self.avisos
                .avisar(
                    &mut c,
                    AvisoNuevo {
                        empresa: Some(empresa),
                        destinatarios: administradores,
                        tipo: TipoAviso::MiembroPendiente,
                        titulo: format!("{nombre} pide entrar al equipo"),
                        detalle: Some(format!(
                            "Se registró con el enlace de {nombre_empresa}. Apruébala o bloquéala en Equipo."
                        )),
                        enlace: Some("/app/equipo".into()),
                        clave: Some(format!("miembro_pendiente:{empresa}:{usuario}")),
                    },
                )
                .await?;
        }
        self.avisar_cambio(&mut c, Some(empresa), "miembros").await?;
        self.transacciones.confirmar(c).await?;
        Ok((empresa, miembro.estado))
    }
}
