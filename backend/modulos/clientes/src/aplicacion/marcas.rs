//! CLI-04 · Las marcas de un cliente: requiere anticipo, no despachar, fraude o preferente, con el motivo.
//!
//! - Las ve quien gestiona pedidos o tiene `ver_clientes`; marca quien gestiona pedidos.
//! - Una vigente por tipo. La quita quien la puso o un administrador (como anular una gestión, GES-07); quitarla
//!   no la borra: queda quién y cuándo.
//! - La auditoría guarda el tipo, no el motivo (texto libre que puede tener datos del cliente).

use std::collections::HashMap;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use nucleo::IdUsuario;

use super::puertos::Marca;
use super::{CasosDeUso, ErrorClientes, MODULO};
use crate::dominio::marca::DatosMarca;

/// Las marcas vigentes de un cliente, con el nombre de quien las puso y si quien pregunta las puede quitar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarcasDelCliente {
    pub(crate) marcas: Vec<(Marca, bool)>,
    pub(crate) nombres: HashMap<IdUsuario, String>,
}

fn se_puede_quitar(actor: &ActorDeEmpresa, marca: &Marca) -> bool {
    CasosDeUso::<()>::exigir_gestion(actor).is_ok()
        && (actor.es_administrador() || marca.creada_por == actor.usuario)
}

fn marca_para_auditoria(marca: &Marca) -> serde_json::Value {
    serde_json::json!({ "marca": marca.id, "tipo": marca.datos.tipo.clave() })
}

impl<C: Send> CasosDeUso<C> {
    /// Las marcas vigentes del cliente, en el orden de los tipos.
    pub(crate) async fn marcas(
        &self,
        actor: &ActorDeEmpresa,
        cliente: i64,
    ) -> Result<MarcasDelCliente, ErrorClientes> {
        Self::exigir_ver(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if !self.marcas.existe(&mut c, actor.empresa, cliente).await? {
            return Err(ErrorClientes::ClienteNoEncontrado);
        }
        let marcas = self.marcas.vigentes(&mut c, actor.empresa, &[cliente]).await?;
        let mut usuarios: Vec<IdUsuario> = marcas.iter().map(|m| m.creada_por).collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        let nombres = self.equipo.nombres(&mut c, actor.empresa, &usuarios).await?;
        self.transacciones.confirmar(c).await?;
        Ok(MarcasDelCliente {
            marcas: marcas
                .into_iter()
                .map(|m| {
                    let quitar = se_puede_quitar(actor, &m);
                    (m, quitar)
                })
                .collect(),
            nombres,
        })
    }

    /// Devuelve la marca con el nombre de quien la puso.
    pub(crate) async fn marcar(
        &self,
        actor: &ActorDeEmpresa,
        cliente: i64,
        datos: DatosMarca,
        ip: IpAddr,
    ) -> Result<(Marca, String), ErrorClientes> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if !self.marcas.existe(&mut c, actor.empresa, cliente).await? {
            return Err(ErrorClientes::ClienteNoEncontrado);
        }
        let marca = self
            .marcas
            .marcar(&mut c, actor.empresa, cliente, &datos, actor.usuario)
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "cliente.marcado", "cliente", cliente)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(marca_para_auditoria(&marca));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa).await?;
        let nombre = self
            .equipo
            .nombres(&mut c, actor.empresa, &[actor.usuario])
            .await?
            .remove(&actor.usuario)
            .unwrap_or_default();
        self.transacciones.confirmar(c).await?;
        Ok((marca, nombre))
    }

    /// `cliente`: el de la ruta; si la marca es de otro, no existe.
    pub(crate) async fn quitar_marca(
        &self,
        actor: &ActorDeEmpresa,
        cliente: i64,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorClientes> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let marca = self
            .marcas
            .marca(&mut c, actor.empresa, id)
            .await?
            .filter(|m| m.cliente == cliente)
            .ok_or(ErrorClientes::MarcaNoEncontrada)?;
        if !se_puede_quitar(actor, &marca) {
            return Err(ErrorClientes::MarcaAjena);
        }
        if !self
            .marcas
            .retirar(&mut c, actor.empresa, id, actor.usuario)
            .await?
        {
            return Err(ErrorClientes::MarcaNoEncontrada);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "cliente.marca_quitada", "cliente", cliente)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(marca_para_auditoria(&marca));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
