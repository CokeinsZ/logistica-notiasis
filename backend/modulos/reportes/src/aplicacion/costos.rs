//! CAJ-01 · Los costos del mes de cada tienda (fase 14): administrativos y publicidad, escritos en la moneda de la
//! tienda, con el valor de sus pedidos creados en ese mes para saber cuánto pesan. Solo administradores; cada cambio
//! queda en la auditoría.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use jiff::civil::Date;
use notificaciones::api::Evento;
use nucleo::{ErrorDeCampo, ErrorPersistencia, IdEmpresa};
use serde_json::json;

use super::puertos::CostoNuevo;
use super::{CasosDeUso, ErrorReportes};
use crate::api::Tienda;
use crate::dominio::costos::{CostoGuardado, Costos, Mes};

/// El tema de los cambios en vivo: recarga los costos y el reporte de quien los tenga abiertos.
pub(crate) const TEMA: &str = "costos";

/// Los costos de una tienda en un mes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CostosDeTienda {
    pub(crate) tienda: Tienda,
    /// `None`: nadie los ha escrito.
    pub(crate) guardado: Option<CostoGuardado>,
    /// El valor de los pedidos de la tienda creados en ese mes.
    pub(crate) valor_creado: i64,
}

/// Los costos de un mes: una fila por tienda de trabajo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CostosDelMes {
    pub(crate) hoy: Date,
    pub(crate) mes: Mes,
    pub(crate) tiendas: Vec<CostosDeTienda>,
}

/// Lo que escribe el administrador, en la unidad menor de la moneda de la tienda.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CostosEscritos {
    pub(crate) tienda: i64,
    pub(crate) mes: Mes,
    pub(crate) administrativos: i64,
    pub(crate) publicidad: i64,
    /// La que se leyó (`None`: no había).
    pub(crate) version: Option<i32>,
}

fn para_auditoria(moneda: &str, c: Costos) -> serde_json::Value {
    json!({ "moneda": moneda, "administrativos": c.administrativos, "publicidad": c.publicidad })
}

impl<C: Send> CasosDeUso<C> {
    /// CAJ-01 · Los costos de un mes (sin elegir: el de hoy) de cada tienda de trabajo.
    pub(crate) async fn costos_del_mes(
        &self,
        actor: &ActorDeEmpresa,
        mes: Option<Mes>,
    ) -> Result<CostosDelMes, ErrorReportes> {
        Self::exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let hoy = self.momento(&mut c, empresa).await?.1.date();
        let mes = mes.unwrap_or_else(|| Mes::de(hoy));
        let guardados = self
            .costos
            .entre(&mut c, empresa, mes, mes, actor.tienda())
            .await?;
        let mut tiendas = Vec::new();
        for tienda in self.tiendas_de_trabajo(&mut c, actor).await? {
            tiendas.push(CostosDeTienda {
                guardado: guardados.iter().find(|g| g.tienda == tienda.id).cloned(),
                valor_creado: self.valor_creado(&mut c, empresa, &tienda, mes).await?,
                tienda,
            });
        }
        self.transacciones.confirmar(c).await?;
        Ok(CostosDelMes { hoy, mes, tiendas })
    }

    /// CAJ-01 · Escribe los costos de una tienda en un mes que ya empezó, con la versión que se leyó.
    pub(crate) async fn guardar_costos_del_mes(
        &self,
        actor: &ActorDeEmpresa,
        escritos: CostosEscritos,
        ip: IpAddr,
    ) -> Result<CostosDeTienda, ErrorReportes> {
        Self::exigir_administrador(actor)?;
        let costos =
            Costos::nuevos(escritos.administrativos, escritos.publicidad).map_err(ErrorReportes::Datos)?;
        let empresa = actor.empresa;
        let mes = escritos.mes;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if mes > Mes::de(self.momento(&mut c, empresa).await?.1.date()) {
            return Err(ErrorDeCampo::nuevo("mes", "Ese mes todavía no empieza.").into());
        }
        let tienda = self
            .tiendas_de_trabajo(&mut c, actor)
            .await?
            .into_iter()
            .find(|t| t.id == escritos.tienda)
            .ok_or(ErrorReportes::TiendaNoEncontrada)?;
        let antes = self
            .costos
            .entre(&mut c, empresa, mes, mes, Some(tienda.id))
            .await?
            .pop();
        let nuevo = CostoNuevo {
            tienda: tienda.id,
            mes,
            moneda: tienda.moneda.clone(),
            costos,
            version: escritos.version,
        };
        let guardado = self
            .costos
            .guardar(&mut c, empresa, nuevo)
            .await?
            .ok_or(ErrorReportes::Cambiado)?;

        let id = format!("{}:{mes}", tienda.id);
        let mut entrada =
            EntradaAuditoria::nueva("reportes", "costos_del_mes.guardados", "costo_del_mes", id)
                .en_empresa(empresa)
                .por(actor.usuario)
                .desde(ip)
                .despues(para_auditoria(&guardado.moneda, guardado.costos));
        if let Some(a) = antes {
            entrada = entrada.antes(para_auditoria(&a.moneda, a.costos));
        }
        self.auditoria.registrar(&mut c, entrada).await?;
        let evento = Evento {
            empresa: Some(empresa.valor()),
            tema: TEMA,
        };
        self.eventos.publicar(&mut c, evento).await?;
        let valor_creado = self.valor_creado(&mut c, empresa, &tienda, mes).await?;
        self.transacciones.confirmar(c).await?;
        Ok(CostosDeTienda {
            tienda,
            guardado: Some(guardado),
            valor_creado,
        })
    }

    /// El valor de los pedidos de una tienda creados en un mes (la base de los porcentajes), en su moneda.
    async fn valor_creado(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        tienda: &Tienda,
        mes: Mes,
    ) -> Result<i64, ErrorPersistencia> {
        let dias = mes.periodo();
        let monedas = self
            .repositorio
            .por_moneda(c, empresa, Some(dias.desde), Some(dias.hasta), Some(tienda.id))
            .await?;
        Ok(monedas
            .iter()
            .filter(|p| p.moneda == tienda.moneda)
            .map(|p| p.todos().valor)
            .sum())
    }
}
