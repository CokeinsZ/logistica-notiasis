//! La empresa del actor: verla, editarla (EMP-06) y transferir la propiedad (EMP-17).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Rol};
use nucleo::IdUsuario;
use serde_json::json;

use super::{CasosDeUso, ErrorEmpresas, MODULO};
use crate::dominio::{Empresa, ErrorDominio, EstadoMiembro, nit, nombre_empresa};

impl<C: Send> CasosDeUso<C> {
    /// Los datos de la empresa con la que se trabaja (cualquier miembro).
    pub(crate) async fn mi_empresa(&self, actor: &ActorDeEmpresa) -> Result<Empresa, ErrorEmpresas> {
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let empresa = self
            .repositorio
            .empresa(&mut c, actor.empresa)
            .await?
            .ok_or(ErrorEmpresas::EmpresaNoEncontrada)?;
        self.transacciones.confirmar(c).await?;
        Ok(empresa)
    }

    /// EMP-06 · Editar el nombre y el NIT (administradores).
    pub(crate) async fn editar_empresa(
        &self,
        actor: &ActorDeEmpresa,
        nombre: &str,
        nit_texto: Option<&str>,
        ip: IpAddr,
    ) -> Result<Empresa, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let mut errores = Vec::new();
        let nombre = nombre_empresa(nombre).map_err(|e| errores.push(e)).ok();
        let nit = nit(nit_texto).map_err(|e| errores.push(e)).ok().flatten();
        let Some(nombre) = nombre.filter(|_| errores.is_empty()) else {
            return Err(ErrorEmpresas::Datos(errores));
        };
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut empresa = self
            .repositorio
            .empresa(&mut c, actor.empresa)
            .await?
            .ok_or(ErrorEmpresas::EmpresaNoEncontrada)?;
        let antes = json!({ "nombre": empresa.nombre, "nit": empresa.nit });
        empresa.nombre = nombre;
        empresa.nit = nit;
        self.repositorio.guardar_empresa(&mut c, &empresa).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "empresa.editada", "empresa", actor.empresa)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(antes)
                .despues(json!({ "nombre": empresa.nombre, "nit": empresa.nit })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "empresa").await?;
        self.transacciones.confirmar(c).await?;
        Ok(empresa)
    }

    /// EMP-17 · Transferir la propiedad a otro miembro activo (queda administrador). El propietario
    /// anterior sigue como administrador.
    pub(crate) async fn transferir_propiedad(
        &self,
        actor: &ActorDeEmpresa,
        nuevo: IdUsuario,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        if !actor.es_propietario {
            return Err(ErrorEmpresas::SoloPropietario);
        }
        if nuevo == actor.usuario {
            return Err(ErrorDominio::Transicion("Ya eres el propietario.").into());
        }
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut destino = self
            .repositorio
            .miembro(&mut c, actor.empresa, nuevo)
            .await?
            .ok_or(ErrorEmpresas::MiembroNoEncontrado)?;
        if destino.estado != EstadoMiembro::Activo {
            return Err(
                ErrorDominio::Transicion("El nuevo propietario debe estar activo en la empresa.").into(),
            );
        }
        let mut actual = self
            .repositorio
            .miembro(&mut c, actor.empresa, actor.usuario)
            .await?
            .ok_or(ErrorEmpresas::MiembroNoEncontrado)?;
        // Primero se quita (solo puede haber un propietario por empresa).
        actual.es_propietario = false;
        self.repositorio.guardar_miembro(&mut c, &actual).await?;
        destino.es_propietario = true;
        destino.rol = Rol::Administrador;
        self.repositorio.guardar_miembro(&mut c, &destino).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "empresa.propiedad_transferida", "empresa", actor.empresa)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(json!({ "propietario": actor.usuario.valor() }))
                .despues(json!({ "propietario": nuevo.valor() })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), "miembros")
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
