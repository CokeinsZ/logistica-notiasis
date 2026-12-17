//! ENV-03 y ENV-04: las oficinas donde el cliente reclama, de cada empresa. Todos los miembros las
//! buscan y copian la dirección; con `editar_envios` se agregan, se editan y se desactivan (no se
//! borran). El municipio se reconoce por el departamento y la ciudad. Una oficina con la dirección de una
//! propuesta se queda con ella (ENV-09, `propuestas.rs`).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};
use serde_json::{Value, json};

use super::puertos::{Guardado, Oficina, PropuestaDeOficina};
use super::{CasosDeUso, Elegida, ErrorEnvios, MODULO};
use crate::dominio::{DatosOficina, IdTransportadora, OficinaParaContar, Pais};

fn para_auditoria(o: &Oficina) -> Value {
    json!({
        "departamento": o.departamento,
        "ciudad": o.ciudad,
        "municipio": o.municipio.as_ref().map(|m| &m.codigo),
        "direccion": o.direccion,
        "transportadora": o.transportadora.as_ref().map(|t| &t.nombre),
        "nota": o.nota,
        "activa": o.activa,
    })
}

fn elegidas(datos: &DatosOficina) -> Vec<Elegida> {
    datos
        .transportadora
        .map(|id| Elegida::nueva("transportadora_id", id))
        .into_iter()
        .collect()
}

/// Lo que se guardó de una oficina, para saber qué propuestas son de su dirección.
fn para_absorber(id: i64, datos: &DatosOficina, municipio: Option<i32>) -> OficinaParaContar {
    OficinaParaContar {
        id,
        municipio,
        departamento: datos.departamento.clone(),
        ciudad: datos.ciudad.clone(),
        direccion: datos.direccion.clone(),
    }
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-03 · Las oficinas de la empresa, de la más usada a la menos en cada ciudad (ENV-09). Las desactivadas
    /// solo las ve quien puede editarlas.
    pub(crate) async fn oficinas(
        &self,
        actor: &ActorDeEmpresa,
        incluir_inactivas: bool,
    ) -> Result<Vec<Oficina>, ErrorEnvios> {
        let incluir_inactivas = incluir_inactivas && actor.puede(Permiso::EditarEnvios);
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self
            .empresas
            .oficinas(&mut c, actor.empresa, incluir_inactivas)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    /// ENV-04 · Agregar una oficina.
    pub(crate) async fn crear_oficina(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosOficina,
        ip: IpAddr,
    ) -> Result<Oficina, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let pais = Pais::inicial();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        self.validar_transportadoras(&mut c, actor.empresa, &pais, &elegidas(&datos), &[])
            .await?;
        let municipio = self
            .catalogo
            .resolver_municipio(&mut c, &pais, &datos.departamento, &datos.ciudad)
            .await?;
        let propuestas = self.usos.propuestas(&mut c, actor.empresa).await?;
        let (creada, _) = self
            .registrar_oficina(&mut c, actor, &datos, municipio, &propuestas, ip)
            .await?;
        self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creada)
    }

    /// Crea la oficina, que se queda con las `propuestas` de su dirección, y la audita (sin avisar ni confirmar).
    /// Devuelve la oficina y cuáles propuestas eran suyas.
    pub(super) async fn registrar_oficina(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        datos: &DatosOficina,
        municipio: Option<i32>,
        propuestas: &[PropuestaDeOficina],
        ip: IpAddr,
    ) -> Result<(Oficina, Vec<i64>), ErrorEnvios> {
        let guardado = Guardado {
            datos,
            municipio,
            por: actor.usuario,
        };
        let id = self.empresas.crear_oficina(c, actor.empresa, guardado).await?;
        let suyas = self
            .absorber_propuestas(c, actor.empresa, &para_absorber(id, datos, municipio), propuestas)
            .await?;
        let creada = self
            .empresas
            .oficina(c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::OficinaNoEncontrada)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "oficina.creada", "oficina", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&creada));
        self.auditar(c, entrada).await?;
        Ok((creada, suyas))
    }

    /// ENV-04 · Editar (o desactivar) una oficina. `version` es la que se leyó: si otra persona la
    /// cambió, 409.
    pub(crate) async fn editar_oficina(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosOficina,
        ip: IpAddr,
    ) -> Result<Oficina, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let pais = Pais::inicial();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .empresas
            .oficina(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::OficinaNoEncontrada)?;
        let ya_tenia: Vec<IdTransportadora> = antes
            .transportadora
            .as_ref()
            .map(|t| IdTransportadora::nuevo(t.id))
            .into_iter()
            .collect();
        self.validar_transportadoras(&mut c, actor.empresa, &pais, &elegidas(&datos), &ya_tenia)
            .await?;
        let municipio = self
            .catalogo
            .resolver_municipio(&mut c, &pais, &datos.departamento, &datos.ciudad)
            .await?;
        let guardado = Guardado {
            datos: &datos,
            municipio,
            por: actor.usuario,
        };
        if !self
            .empresas
            .editar_oficina(&mut c, actor.empresa, id, version, guardado)
            .await?
        {
            return Err(ErrorEnvios::Cambiado);
        }
        let propuestas = self.usos.propuestas(&mut c, actor.empresa).await?;
        self.absorber_propuestas(
            &mut c,
            actor.empresa,
            &para_absorber(id, &datos, municipio),
            &propuestas,
        )
        .await?;
        let despues = self
            .empresas
            .oficina(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorEnvios::OficinaNoEncontrada)?;
        let accion = if antes.activa && !despues.activa {
            "oficina.desactivada"
        } else {
            "oficina.editada"
        };
        let entrada = EntradaAuditoria::nueva(MODULO, accion, "oficina", id)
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
}
