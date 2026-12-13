//! NOT-01 · Plantillas de WhatsApp de la empresa: las edita un administrador; quien gestiona pedidos ve las
//! activas (para escribirle al cliente desde Mi día). Cada cambio queda en la auditoría y avisa a las
//! pantallas abiertas.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};

use super::puertos::Plantilla;
use super::{CasosDeUso, ErrorNotificaciones, MODULO};
use crate::api::Evento;
use crate::dominio::plantilla::{DatosPlantilla, PLANTILLAS_POR_EMPRESA};

/// Tema de los cambios en vivo de las plantillas.
pub(crate) const TEMA: &str = "plantillas";

fn para_auditoria(d: &DatosPlantilla) -> serde_json::Value {
    serde_json::json!({
        "nombre": d.nombre,
        "para_aviso": d.para_aviso,
        "con_anticipo": d.con_anticipo,
        "filtro_producto": d.filtro_producto,
        "mensaje": d.mensaje,
        "datos": d.datos,
        "activa": d.activa,
        "orden": d.orden,
    })
}

impl<C: Send> CasosDeUso<C> {
    fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorNotificaciones> {
        if actor.es_administrador() {
            Ok(())
        } else {
            Err(ErrorNotificaciones::SinPermiso)
        }
    }

    /// Las plantillas por orden y nombre: todas para un administrador, las activas para quien gestiona
    /// pedidos.
    pub(crate) async fn plantillas(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<Plantilla>, ErrorNotificaciones> {
        let solo_activas = if actor.es_administrador() {
            false
        } else if actor.puede(Permiso::GestionarPedidos) {
            true
        } else {
            return Err(ErrorNotificaciones::SinPermiso);
        };
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self.plantillas.lista(&mut c, actor.empresa, solo_activas).await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    pub(crate) async fn crear_plantilla(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosPlantilla,
        ip: IpAddr,
    ) -> Result<Plantilla, ErrorNotificaciones> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if self.plantillas.contar(&mut c, actor.empresa).await? >= PLANTILLAS_POR_EMPRESA {
            return Err(ErrorNotificaciones::DemasiadasPlantillas);
        }
        let creada = self
            .plantillas
            .crear(&mut c, actor.empresa, &datos, actor.usuario)
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "plantilla.creada", "plantilla", creada.id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&creada.datos));
        self.registrar_cambio(&mut c, actor, entrada).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creada)
    }

    pub(crate) async fn editar_plantilla(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosPlantilla,
        ip: IpAddr,
    ) -> Result<Plantilla, ErrorNotificaciones> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .plantillas
            .obtener(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorNotificaciones::PlantillaNoEncontrada)?;
        let despues = self
            .plantillas
            .editar(&mut c, actor.empresa, id, version, &datos, actor.usuario)
            .await?
            .ok_or(ErrorNotificaciones::Cambiado)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "plantilla.editada", "plantilla", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes.datos))
            .despues(para_auditoria(&despues.datos));
        self.registrar_cambio(&mut c, actor, entrada).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// Se borra del todo: para que deje de salir sin perderla, se desactiva.
    pub(crate) async fn borrar_plantilla(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorNotificaciones> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .plantillas
            .obtener(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorNotificaciones::PlantillaNoEncontrada)?;
        if !self.plantillas.borrar(&mut c, actor.empresa, id).await? {
            return Err(ErrorNotificaciones::PlantillaNoEncontrada);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "plantilla.borrada", "plantilla", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes.datos));
        self.registrar_cambio(&mut c, actor, entrada).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    async fn registrar_cambio(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        entrada: EntradaAuditoria,
    ) -> Result<(), ErrorNotificaciones> {
        self.auditoria.registrar(c, entrada).await?;
        let evento = Evento {
            empresa: Some(actor.empresa.valor()),
            tema: TEMA,
        };
        self.eventos.publicar(c, evento).await?;
        Ok(())
    }
}
