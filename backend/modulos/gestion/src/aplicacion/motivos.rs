//! CFG-04 · Los motivos de cancelación de la empresa: al cancelar un pedido se elige uno (GES-06) y el desempeño
//! los cuenta por periodo y producto (REP-07, en `reportes`).
//!
//! - Los administra un administrador: hasta 30 activos (la lista que ve quien cancela). Uno que ya está en
//!   gestiones no se borra: se desactiva (lo ya cancelado lo conserva).
//! - Con motivos activos, cancelar pide uno de ellos; sin motivos, se cancela como antes.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use nucleo::{ErrorPersistencia, IdEmpresa};

use super::puertos::Motivo;
use super::{CasosDeUso, ErrorGestion, MODULO};
use crate::dominio::motivo::{DatosMotivo, MOTIVOS_ACTIVOS};

/// Tema de los cambios en vivo de los motivos.
pub(crate) const TEMA_MOTIVOS: &str = "motivos";

fn motivo_para_auditoria(d: &DatosMotivo) -> serde_json::Value {
    serde_json::json!({ "nombre": d.nombre, "activo": d.activo, "orden": d.orden })
}

impl<C: Send> CasosDeUso<C> {
    /// CFG-04 · Los motivos por orden y nombre: todos para un administrador, los activos para quien gestiona
    /// pedidos.
    pub(crate) async fn motivos(&self, actor: &ActorDeEmpresa) -> Result<Vec<Motivo>, ErrorGestion> {
        let solo_activos = if actor.es_administrador() {
            false
        } else {
            Self::exigir_gestion(actor)?;
            true
        };
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self
            .repositorio
            .motivos(&mut c, actor.empresa, solo_activos)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    /// GES-06 · Revisa el motivo de un cancelado: con motivos activos hay que elegir uno de ellos.
    pub(crate) async fn revisar_motivo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        motivo: Option<i64>,
    ) -> Result<(), ErrorGestion> {
        let activos = self.repositorio.motivos_activos(c, empresa).await?;
        match motivo {
            Some(id) if !activos.contains(&id) => Err(ErrorGestion::de_campo(
                "motivo_id",
                "Ese motivo ya no está en la lista: elige otro.",
            )),
            None if !activos.is_empty() => {
                Err(ErrorGestion::de_campo("motivo_id", "Elige por qué se canceló."))
            }
            _ => Ok(()),
        }
    }

    async fn exigir_cupo_de_motivos(&self, c: &mut C, empresa: IdEmpresa) -> Result<(), ErrorGestion> {
        if self.repositorio.motivos_activos(c, empresa).await?.len() >= MOTIVOS_ACTIVOS {
            return Err(ErrorGestion::DemasiadosMotivos);
        }
        Ok(())
    }

    pub(crate) async fn crear_motivo(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosMotivo,
        ip: IpAddr,
    ) -> Result<Motivo, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if datos.activo {
            self.exigir_cupo_de_motivos(&mut c, actor.empresa).await?;
        }
        let creado = self
            .repositorio
            .crear_motivo(&mut c, actor.empresa, &datos)
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "motivo.creado", "motivo", creado.id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(motivo_para_auditoria(&creado.datos));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa, TEMA_MOTIVOS).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creado)
    }

    /// Cambiarle el nombre también cambia cómo se ven los cancelados que ya lo tienen (no así los totales de lo
    /// borrado a los 3 meses, que guardan el nombre de ese momento).
    pub(crate) async fn editar_motivo(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosMotivo,
        ip: IpAddr,
    ) -> Result<Motivo, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorGestion::MotivoNoEncontrado)?;
        if datos.activo && !antes.datos.activo {
            self.exigir_cupo_de_motivos(&mut c, actor.empresa).await?;
        }
        let despues = self
            .repositorio
            .editar_motivo(&mut c, actor.empresa, id, version, &datos)
            .await?
            .ok_or(ErrorGestion::Cambiado)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "motivo.editado", "motivo", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(motivo_para_auditoria(&antes.datos))
            .despues(motivo_para_auditoria(&despues.datos));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa, TEMA_MOTIVOS).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// Solo se borra si no está en ninguna gestión (anulada o no): si ya se usó, se desactiva.
    pub(crate) async fn borrar_motivo(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorGestion::MotivoNoEncontrado)?;
        if antes.gestiones > 0 {
            return Err(ErrorGestion::MotivoEnUso);
        }
        if !self.repositorio.borrar_motivo(&mut c, actor.empresa, id).await? {
            return Err(ErrorGestion::MotivoNoEncontrado);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "motivo.borrado", "motivo", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(motivo_para_auditoria(&antes.datos));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor.empresa, TEMA_MOTIVOS).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}

/// Si el motivo se borró justo antes de guardar el cancelado, la llave de la base lo rechaza: es un error del campo,
/// no un motivo en uso.
pub(crate) fn motivo_que_ya_no_esta(error: ErrorPersistencia) -> ErrorGestion {
    match &error {
        ErrorPersistencia::Restriccion { restriccion } if restriccion == "gestion_motivo_fk" => {
            ErrorGestion::de_campo("motivo_id", "Ese motivo ya no está en la lista: elige otro.")
        }
        _ => ErrorGestion::from(error),
    }
}
