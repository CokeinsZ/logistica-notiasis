//! EMP-15 · Perfiles de permisos de la empresa (los tres iniciales se crean con ella).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};
use nucleo::ErrorDeCampo;
use serde_json::json;

use super::puertos::Perfil;
use super::{CasosDeUso, ErrorEmpresas, MODULO};
use crate::dominio::nombre_perfil;

/// Datos de un perfil (crear o editar).
#[derive(Debug, Clone)]
pub(crate) struct DatosPerfil {
    pub(crate) nombre: String,
    pub(crate) descripcion: Option<String>,
    pub(crate) permisos: Vec<Permiso>,
}

fn validar(datos: DatosPerfil, id: i64) -> Result<Perfil, ErrorEmpresas> {
    let nombre = nombre_perfil(&datos.nombre).map_err(ErrorEmpresas::de_campo)?;
    let descripcion = datos
        .descripcion
        .map(|d| d.trim().to_owned())
        .filter(|d| !d.is_empty());
    if descripcion.as_ref().is_some_and(|d| d.chars().count() > 300) {
        return Err(ErrorEmpresas::de_campo(ErrorDeCampo::nuevo(
            "descripcion",
            "Usa como máximo 300 caracteres.",
        )));
    }
    let mut permisos = datos.permisos;
    permisos.sort();
    permisos.dedup();
    Ok(Perfil {
        id,
        nombre,
        descripcion,
        permisos,
    })
}

impl<C: Send> CasosDeUso<C> {
    pub(crate) async fn perfiles(&self, actor: &ActorDeEmpresa) -> Result<Vec<Perfil>, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let perfiles = self.repositorio.perfiles(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(perfiles)
    }

    pub(crate) async fn crear_perfil(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosPerfil,
        ip: IpAddr,
    ) -> Result<Perfil, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut perfil = validar(datos, 0)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        perfil.id = self
            .repositorio
            .crear_perfil(&mut c, actor.empresa, &perfil)
            .await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "perfil.creado", "perfil", perfil.id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .despues(json!({ "nombre": perfil.nombre, "permisos": perfil.permisos })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "perfiles")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(perfil)
    }

    pub(crate) async fn editar_perfil(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        datos: DatosPerfil,
        ip: IpAddr,
    ) -> Result<Perfil, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let perfil = validar(datos, id)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .perfil(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEmpresas::PerfilNoEncontrado)?;
        self.repositorio
            .guardar_perfil(&mut c, actor.empresa, &perfil)
            .await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "perfil.editado", "perfil", id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(json!({ "nombre": antes.nombre, "permisos": antes.permisos }))
                .despues(json!({ "nombre": perfil.nombre, "permisos": perfil.permisos })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "perfiles")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(perfil)
    }

    pub(crate) async fn borrar_perfil(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .perfil(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEmpresas::PerfilNoEncontrado)?;
        self.repositorio.borrar_perfil(&mut c, actor.empresa, id).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "perfil.borrado", "perfil", id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(json!({ "nombre": antes.nombre, "permisos": antes.permisos })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "perfiles")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
