//! ENV-01 y ENV-02: la transportadora recomendada por ciudad de cada empresa. Todos los miembros la
//! consultan; con `editar_envios` se agrega, se edita y se borra. El municipio se reconoce por el
//! nombre de la ciudad (sin departamento: un alias o el único municipio con ese nombre).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use serde_json::{Value, json};

use super::puertos::{Guardado, Recomendacion};
use super::{CasosDeUso, Elegida, ErrorEnvios, MODULO};
use crate::dominio::{DatosRecomendacion, IdTransportadora, Pais};

fn para_auditoria(r: &Recomendacion) -> Value {
    json!({
        "ciudad": r.ciudad,
        "municipio": r.municipio.as_ref().map(|m| &m.codigo),
        "transportadora": r.transportadora.nombre,
        "alterna": r.alterna.as_ref().map(|a| &a.nombre),
        "nota": r.nota,
    })
}

fn elegidas(datos: &DatosRecomendacion) -> Vec<Elegida> {
    let mut elegidas = vec![Elegida {
        campo: "transportadora_id",
        id: datos.transportadora,
    }];
    elegidas.extend(datos.alterna.map(|id| Elegida {
        campo: "alterna_id",
        id,
    }));
    elegidas
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-01 · Las recomendaciones de la empresa, por ciudad.
    pub(crate) async fn recomendaciones(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<Recomendacion>, ErrorEnvios> {
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self.empresas.recomendaciones(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    /// ENV-02 · Agregar la recomendación de una ciudad que no está en la lista.
    pub(crate) async fn crear_recomendacion(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosRecomendacion,
        ip: IpAddr,
    ) -> Result<Recomendacion, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let pais = Pais::inicial();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        self.validar_transportadoras(&mut c, actor.empresa, &pais, &elegidas(&datos), &[])
            .await?;
        let municipio = self
            .catalogo
            .resolver_municipio(&mut c, &pais, "", &datos.ciudad)
            .await?;
        let guardado = Guardado {
            datos: &datos,
            municipio,
            por: actor.usuario,
        };
        let id = self
            .empresas
            .crear_recomendacion(&mut c, actor.empresa, guardado)
            .await?;
        let creada = self
            .empresas
            .recomendacion(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::RecomendacionNoEncontrada)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "recomendacion.creada", "recomendacion", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&creada));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creada)
    }

    /// ENV-02 · Editar una recomendación. `version` es la que se leyó: si otra persona la cambió, 409.
    pub(crate) async fn editar_recomendacion(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosRecomendacion,
        ip: IpAddr,
    ) -> Result<Recomendacion, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let pais = Pais::inicial();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .empresas
            .recomendacion(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::RecomendacionNoEncontrada)?;
        let ya_tenia: Vec<_> = std::iter::once(antes.transportadora.id)
            .chain(antes.alterna.as_ref().map(|a| a.id))
            .map(IdTransportadora::nuevo)
            .collect();
        self.validar_transportadoras(&mut c, actor.empresa, &pais, &elegidas(&datos), &ya_tenia)
            .await?;
        let municipio = self
            .catalogo
            .resolver_municipio(&mut c, &pais, "", &datos.ciudad)
            .await?;
        let guardado = Guardado {
            datos: &datos,
            municipio,
            por: actor.usuario,
        };
        if !self
            .empresas
            .editar_recomendacion(&mut c, actor.empresa, id, version, guardado)
            .await?
        {
            return Err(ErrorEnvios::Cambiado);
        }
        let despues = self
            .empresas
            .recomendacion(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::RecomendacionNoEncontrada)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "recomendacion.editada", "recomendacion", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes))
            .despues(para_auditoria(&despues));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// ENV-02 · Borrar una recomendación.
    pub(crate) async fn borrar_recomendacion(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .empresas
            .recomendacion(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::RecomendacionNoEncontrada)?;
        if !self
            .empresas
            .borrar_recomendacion(&mut c, actor.empresa, id)
            .await?
        {
            return Err(ErrorEnvios::RecomendacionNoEncontrada);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "recomendacion.borrada", "recomendacion", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
