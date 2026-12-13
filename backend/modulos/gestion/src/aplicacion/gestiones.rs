//! GES-05 a GES-07 · Registrar avisos, programados y marcas, y anularlos.
//!
//! - Los avisos y los programados solo van con el pedido pendiente de confirmar.
//! - Una marca (confirmado o cancelado) va con el pedido pendiente o, si Dropi ya lo sacó de pendiente hace
//!   poco y esa salida quedó sin marcar, como **marca tardía**: la salida pasa a quien marcó.
//! - Anular la pide quien la registró o un administrador; si la marca tenía salidas atribuidas, pasan a la
//!   marca anterior o quedan sin marcar.

use std::collections::HashMap;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use nucleo::IdUsuario;

use super::atribucion::{reatribuir_sin, salida_sin_marcar};
use super::motivos::motivo_que_ya_no_esta;
use super::puertos::NuevaGestion;
use super::{CasosDeUso, ErrorGestion, MODULO, TEMA};
use crate::dominio::{DatosGestion, EstadoDeGestion, Gestion, Resultado};

/// Una gestión recién registrada y cómo quedó el pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GestionRegistrada {
    pub(crate) gestion: Gestion,
    pub(crate) estado: EstadoDeGestion,
    /// Se marcó después de que Dropi lo sacó de pendiente: la salida quedó a nombre de quien marcó.
    pub(crate) tardia: bool,
    /// Los nombres de quienes aparecen en el estado.
    pub(crate) nombres: HashMap<IdUsuario, String>,
}

/// Lo que llega para registrar, sin validar contra el día de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GestionEscrita {
    pub(crate) resultado: crate::dominio::Resultado,
    pub(crate) programada_para: Option<jiff::civil::Date>,
    pub(crate) esperando_anticipo: bool,
    pub(crate) nota: Option<String>,
    /// GES-06 · El motivo de un cancelado.
    pub(crate) motivo: Option<i64>,
}

impl<C: Send> CasosDeUso<C> {
    /// GES-05 y GES-06 · Registra una gestión del pedido.
    pub(crate) async fn registrar_gestion(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
        escrita: GestionEscrita,
    ) -> Result<GestionRegistrada, ErrorGestion> {
        Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, _) = self.momento(&mut c, empresa).await?;
        let datos = DatosGestion::nuevos(
            escrita.resultado,
            escrita.programada_para,
            escrita.esperando_anticipo,
            escrita.nota.as_deref(),
            escrita.motivo,
            momento.hoy,
        )
        .map_err(ErrorGestion::Datos)?;
        if datos.resultado == Resultado::Cancelado {
            self.revisar_motivo(&mut c, empresa, datos.motivo).await?;
        }
        let el_pedido = self
            .otros
            .pedido_para_gestionar(&mut c, empresa, pedido)
            .await?
            .filter(|p| !p.retirado)
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        let salida_tardia = if el_pedido.pendiente() {
            None
        } else if datos.resultado.es_marca() {
            let salida = salida_sin_marcar(
                self.repositorio.as_ref(),
                self.otros.as_ref(),
                &mut c,
                empresa,
                &el_pedido,
                momento.ahora,
            )
            .await?;
            Some(salida.ok_or(ErrorGestion::PedidoNoPendiente)?)
        } else {
            return Err(ErrorGestion::PedidoNoPendiente);
        };
        let gestion = self
            .repositorio
            .registrar(
                &mut c,
                empresa,
                &NuevaGestion {
                    pedido,
                    datos,
                    usuario: actor.usuario,
                    registrada_en: momento.ahora,
                    fecha: momento.hoy,
                    hora: momento.hora,
                },
            )
            .await
            .map_err(motivo_que_ya_no_esta)?;
        // GES-15 · Ya lo gestionó: si lo tenía tomado, queda libre (lo repartido o asignado a mano sigue siendo suyo).
        self.asignaciones
            .soltar(&mut c, empresa, pedido, actor.usuario)
            .await?;
        if let Some(salida) = &salida_tardia {
            let tomada = self
                .repositorio
                .reatribuir(
                    &mut c,
                    empresa,
                    salida.historial,
                    Some((actor.usuario, gestion.id)),
                    true,
                )
                .await?;
            if !tomada {
                // Otra persona marcó tarde al mismo tiempo y se quedó con la salida.
                return Err(ErrorGestion::PedidoNoPendiente);
            }
        }
        let gestiones = self.repositorio.gestiones(&mut c, empresa, &[pedido]).await?;
        let mut usuarios: Vec<IdUsuario> = gestiones.iter().map(|g| g.usuario).collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        let nombres = self.equipo.nombres(&mut c, empresa, &usuarios).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(GestionRegistrada {
            gestion,
            estado: EstadoDeGestion::de(&gestiones, momento.hoy),
            tardia: salida_tardia.is_some(),
            nombres,
        })
    }

    /// GES-07 · Anula una gestión (la de quien la registró, o cualquiera si es un administrador): las de
    /// confirmación piden `gestionar_pedidos`; las de novedad u oficina, `gestionar_seguimiento`.
    pub(crate) async fn anular_gestion(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        let gestiona = Self::exigir_gestion(actor);
        if gestiona.is_err() && Self::exigir_seguimiento(actor).is_err() {
            return Err(ErrorGestion::SinPermiso);
        }
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let Some(gestion) = self.repositorio.gestion(&mut c, empresa, id).await? else {
            // GES-18 y GES-19 · Una de novedad u oficina.
            self.anular_seguimiento(&mut c, actor, id, ip)
                .await?
                .ok_or(ErrorGestion::GestionNoEncontrada)?;
            self.transacciones.confirmar(c).await?;
            return Ok(());
        };
        gestiona?;
        if gestion.usuario != actor.usuario && !actor.es_administrador() {
            return Err(ErrorGestion::Ajena);
        }
        if !self
            .repositorio
            .anular(&mut c, empresa, id, actor.usuario, self.reloj.ahora())
            .await?
        {
            return Err(ErrorGestion::GestionNoEncontrada);
        }
        if gestion.resultado.es_marca() {
            reatribuir_sin(self.repositorio.as_ref(), &mut c, empresa, &gestion).await?;
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "gestion.anulada", "gestion", id)
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(serde_json::json!({
                "pedido_id": gestion.pedido,
                "resultado": gestion.resultado.clave(),
                "usuario_id": gestion.usuario.valor(),
                "registrada_en": gestion.registrada_en.to_string(),
                "programada_para": gestion.programada_para.map(|d| d.to_string()),
                "nota": gestion.nota,
                "motivo": gestion.motivo.as_ref().map(|(_, nombre)| nombre),
            }));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
