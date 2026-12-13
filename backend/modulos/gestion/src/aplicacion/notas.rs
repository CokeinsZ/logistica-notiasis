//! Notas del pedido con etiquetas (GES-10) y las etiquetas de la empresa (CFG-03).
//!
//! - Escribir notas pide `gestionar_pedidos`; borrarlas (borrado lógico, auditado), `borrar_notas`.
//! - Cada nota guarda el estado del pedido en Dropi cuando se escribió.
//! - Las etiquetas las administra un administrador: hasta 40 activas (los botones rápidos). Una etiqueta que ya
//!   está en notas no se borra: se desactiva.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};

use super::puertos::{Etiqueta, Nota, NuevaNota};
use super::{CasosDeUso, ErrorGestion, MODULO, TEMA};
use crate::dominio::nota::{DatosEtiqueta, DatosNota, ETIQUETAS_ACTIVAS};

/// Tema de los cambios en vivo de las etiquetas.
pub(crate) const TEMA_ETIQUETAS: &str = "etiquetas";

fn etiqueta_para_auditoria(d: &DatosEtiqueta) -> serde_json::Value {
    serde_json::json!({ "nombre": d.nombre, "activa": d.activa, "orden": d.orden })
}

impl<C: Send> CasosDeUso<C> {
    /// GES-10 · Agrega una nota al pedido (en cualquier grupo).
    pub(crate) async fn agregar_nota(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
        datos: DatosNota,
    ) -> Result<(Nota, String), ErrorGestion> {
        Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let el_pedido = self
            .otros
            .pedidos(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .next()
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        if !datos.etiquetas.is_empty() {
            let activas = self.repositorio.etiquetas(&mut c, empresa, true).await?;
            if !datos.etiquetas.iter().all(|e| activas.iter().any(|a| a.id == *e)) {
                return Err(ErrorGestion::de_campo(
                    "etiquetas",
                    "Una de las etiquetas ya no existe o se desactivó. Recarga y vuelve a elegir.",
                ));
            }
        }
        let nota = self
            .repositorio
            .agregar_nota(
                &mut c,
                empresa,
                &NuevaNota {
                    pedido,
                    datos,
                    usuario: actor.usuario,
                    estado_externo_id: el_pedido.estado_externo_id,
                    creada_en: self.reloj.ahora(),
                },
            )
            .await?;
        let nombre = self.nombre_de(&mut c, actor).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok((nota, nombre))
    }

    /// GES-10 · Borra una nota (queda en la base y en la auditoría).
    pub(crate) async fn borrar_nota(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        if !actor.puede(Permiso::BorrarNotas) {
            return Err(ErrorGestion::SinPermiso);
        }
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let nota = self
            .repositorio
            .nota(&mut c, empresa, id)
            .await?
            .ok_or(ErrorGestion::NotaNoEncontrada)?;
        if !self
            .repositorio
            .borrar_nota(&mut c, empresa, id, actor.usuario, self.reloj.ahora())
            .await?
        {
            return Err(ErrorGestion::NotaNoEncontrada);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "nota.borrada", "nota", id)
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(serde_json::json!({
                "pedido_id": nota.pedido,
                "usuario_id": nota.usuario.valor(),
                "texto": nota.texto,
                "etiquetas": nota.etiquetas.iter().map(|(_, nombre)| nombre).collect::<Vec<_>>(),
                "creada_en": nota.creada_en.to_string(),
            }));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// CFG-03 · Las etiquetas por orden y nombre: todas para un administrador, las activas para quien gestiona
    /// pedidos.
    pub(crate) async fn etiquetas(&self, actor: &ActorDeEmpresa) -> Result<Vec<Etiqueta>, ErrorGestion> {
        let solo_activas = if actor.es_administrador() {
            false
        } else {
            Self::exigir_gestion(actor)?;
            true
        };
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self
            .repositorio
            .etiquetas(&mut c, actor.empresa, solo_activas)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    async fn exigir_cupo(&self, c: &mut C, actor: &ActorDeEmpresa) -> Result<(), ErrorGestion> {
        let activas = self.repositorio.etiquetas(c, actor.empresa, true).await?;
        if activas.len() >= ETIQUETAS_ACTIVAS {
            return Err(ErrorGestion::DemasiadasEtiquetas);
        }
        Ok(())
    }

    pub(crate) async fn crear_etiqueta(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosEtiqueta,
        ip: IpAddr,
    ) -> Result<Etiqueta, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if datos.activa {
            self.exigir_cupo(&mut c, actor).await?;
        }
        let creada = self
            .repositorio
            .crear_etiqueta(&mut c, actor.empresa, &datos)
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "etiqueta.creada", "etiqueta", creada.id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(etiqueta_para_auditoria(&creada.datos));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa, TEMA_ETIQUETAS).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creada)
    }

    pub(crate) async fn editar_etiqueta(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosEtiqueta,
        ip: IpAddr,
    ) -> Result<Etiqueta, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .etiqueta(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorGestion::EtiquetaNoEncontrada)?;
        if datos.activa && !antes.datos.activa {
            self.exigir_cupo(&mut c, actor).await?;
        }
        let despues = self
            .repositorio
            .editar_etiqueta(&mut c, actor.empresa, id, version, &datos)
            .await?
            .ok_or(ErrorGestion::Cambiado)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "etiqueta.editada", "etiqueta", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(etiqueta_para_auditoria(&antes.datos))
            .despues(etiqueta_para_auditoria(&despues.datos));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa, TEMA_ETIQUETAS).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// Solo se borra si no está en ninguna nota (borrada o no): si ya se usó, se desactiva.
    pub(crate) async fn borrar_etiqueta(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .etiqueta(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorGestion::EtiquetaNoEncontrada)?;
        if antes.notas > 0 {
            return Err(ErrorGestion::EtiquetaEnUso);
        }
        if !self
            .repositorio
            .borrar_etiqueta(&mut c, actor.empresa, id)
            .await?
        {
            return Err(ErrorGestion::EtiquetaNoEncontrada);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "etiqueta.borrada", "etiqueta", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(etiqueta_para_auditoria(&antes.datos));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa, TEMA_ETIQUETAS).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
