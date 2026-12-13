//! Las transportadoras con que trabaja la empresa. Las ve cualquier miembro (los formularios de
//! recomendaciones y oficinas ofrecen solo estas); con `editar_envios` se eligen de los catálogos de
//! los países, cada una con una nota. Se guardan con la `version` que se leyó: si otra persona cambió
//! la lista, 409.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use nucleo::ErrorDeCampo;
use serde_json::{Value, json};

use super::puertos::TransportadoraDeEmpresa;
use super::{CasosDeUso, ErrorEnvios, MODULO};
use crate::dominio::DatosTransportadorasDeEmpresa;

/// La lista con su versión (la que se envía al cambiarla).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransportadorasConVersion {
    pub(crate) transportadoras: Vec<TransportadoraDeEmpresa>,
    pub(crate) version: String,
}

impl From<Vec<TransportadoraDeEmpresa>> for TransportadorasConVersion {
    fn from(transportadoras: Vec<TransportadoraDeEmpresa>) -> Self {
        Self {
            version: version(&transportadoras),
            transportadoras,
        }
    }
}

/// FNV-1a de 64 bits sobre «id=nota» de cada una, en orden de id.
fn version(lista: &[TransportadoraDeEmpresa]) -> String {
    let mut partes: Vec<(i16, &str)> = lista
        .iter()
        .map(|t| (t.id, t.nota.as_deref().unwrap_or_default()))
        .collect();
    partes.sort_unstable();
    let canonico = partes
        .iter()
        .map(|(id, nota)| format!("{id}={nota}"))
        .collect::<Vec<_>>()
        .join("\n");
    let huella = canonico.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{huella:016x}")
}

fn para_auditoria(lista: &[TransportadoraDeEmpresa]) -> Value {
    let transportadoras: Vec<Value> = lista
        .iter()
        .map(|t| json!({ "pais": t.pais, "nombre": t.nombre, "nota": t.nota }))
        .collect();
    json!({ "transportadoras": transportadoras })
}

impl<C: Send> CasosDeUso<C> {
    /// Las transportadoras con que trabaja la empresa (cualquier miembro).
    pub(crate) async fn transportadoras_de_la_empresa(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<TransportadorasConVersion, ErrorEnvios> {
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self
            .empresas
            .transportadoras_de_la_empresa(&mut c, actor.empresa)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista.into())
    }

    /// Cambiar la lista (`editar_envios`). Cada una existe en el catálogo de su país; una que la
    /// plataforma desactivó se queda si ya estaba, pero no se agrega. Quitar una no cambia las
    /// recomendaciones ni las oficinas que la tienen: la conservan hasta que alguien las edite.
    pub(crate) async fn guardar_transportadoras_de_la_empresa(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosTransportadorasDeEmpresa,
        version_leida: &str,
        ip: IpAddr,
    ) -> Result<TransportadorasConVersion, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .empresas
            .transportadoras_de_la_empresa(&mut c, actor.empresa)
            .await?;
        if version(&antes) != version_leida {
            return Err(ErrorEnvios::Cambiado);
        }
        let catalogo = self.catalogo.transportadoras(&mut c, None, true).await?;
        let mut errores: Vec<ErrorDeCampo> = datos
            .ids()
            .filter_map(|id| match catalogo.iter().find(|t| t.id == id) {
                None => Some(ErrorDeCampo::nuevo(
                    "transportadoras",
                    "Una de las transportadoras ya no existe. Recarga la página.",
                )),
                Some(t) if !t.activa && !antes.iter().any(|a| a.id == id.valor()) => {
                    Some(ErrorDeCampo::nuevo(
                        "transportadoras",
                        format!("{} está desactivada: no se puede agregar.", t.nombre),
                    ))
                }
                Some(_) => None,
            })
            .collect();
        errores.dedup();
        if !errores.is_empty() {
            return Err(ErrorEnvios::Datos(errores));
        }
        self.empresas
            .guardar_transportadoras(&mut c, actor.empresa, &datos)
            .await?;
        let despues = self
            .empresas
            .transportadoras_de_la_empresa(&mut c, actor.empresa)
            .await?;
        if despues != antes {
            let entrada = EntradaAuditoria::nueva(
                MODULO,
                "transportadoras_de_empresa.cambiadas",
                "empresa",
                actor.empresa,
            )
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes))
            .despues(para_auditoria(&despues));
            self.auditar(&mut c, entrada).await?;
            self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        }
        self.transacciones.confirmar(c).await?;
        Ok(despues.into())
    }
}
