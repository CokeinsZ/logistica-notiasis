//! GES-17 · Anticipos recibidos: cuánto pagó el cliente por adelantado, por qué medio y, si se tiene, el
//! comprobante (imagen o PDF ya subido a `archivos`). Uno vigente por pedido; anularlo lo pide quien lo
//! registró o un administrador. Los dos cambios quedan en la auditoría (es dinero).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;

use super::puertos::Anticipo;
use super::{CasosDeUso, ErrorGestion, MODULO, TEMA};
use crate::dominio::anticipo::DatosAnticipo;

fn para_auditoria(a: &Anticipo) -> serde_json::Value {
    serde_json::json!({
        "pedido_id": a.pedido,
        "monto": a.datos.monto,
        "medio": a.datos.medio.clave(),
        "referencia": a.datos.referencia,
        "comprobante_id": a.datos.comprobante,
        "registrado_por": a.registrado_por.valor(),
    })
}

impl<C: Send> CasosDeUso<C> {
    pub(crate) async fn registrar_anticipo(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
        datos: DatosAnticipo,
        ip: IpAddr,
    ) -> Result<(Anticipo, String), ErrorGestion> {
        Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if self.otros.pedidos(&mut c, empresa, &[pedido]).await?.is_empty() {
            return Err(ErrorGestion::PedidoNoEncontrado);
        }
        if self
            .repositorio
            .anticipos(&mut c, empresa, pedido)
            .await?
            .iter()
            .any(|a| a.anulado.is_none())
        {
            return Err(ErrorGestion::AnticipoVigente);
        }
        let anticipo = self
            .repositorio
            .registrar_anticipo(&mut c, empresa, pedido, &datos, actor.usuario, self.reloj.ahora())
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "anticipo.registrado", "anticipo", anticipo.id)
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&anticipo));
        self.auditar(&mut c, entrada).await?;
        let nombre = self.nombre_de(&mut c, actor).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok((anticipo, nombre))
    }

    pub(crate) async fn anular_anticipo(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let anticipo = self
            .repositorio
            .anticipo(&mut c, empresa, id)
            .await?
            .filter(|a| a.anulado.is_none())
            .ok_or(ErrorGestion::AnticipoNoEncontrado)?;
        if anticipo.registrado_por != actor.usuario && !actor.es_administrador() {
            return Err(ErrorGestion::Ajena);
        }
        if !self
            .repositorio
            .anular_anticipo(&mut c, empresa, id, actor.usuario, self.reloj.ahora())
            .await?
        {
            return Err(ErrorGestion::AnticipoNoEncontrado);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "anticipo.anulado", "anticipo", id)
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&anticipo));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
