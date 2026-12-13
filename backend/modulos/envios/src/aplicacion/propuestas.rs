//! ENV-09 · Los usos de las oficinas y las oficinas propuestas a partir de las direcciones de los pedidos (las
//! reglas, en `dominio/propuesta.rs`).
//!
//! - El worker revisa cada empresa una vez por hora ([`revisar`], por `api::revisar_oficinas`); quien edita envíos
//!   puede revisar en el momento.
//! - Las propuestas las ve y las descarta quien tiene `editar_envios`. Una descartada no se vuelve a proponer
//!   mientras algún pedido guardado tenga esa dirección.
//! - Una oficina que se agrega (o se edita) con la dirección de una propuesta se queda con ella: la propuesta se
//!   borra y sus pedidos pasan a ser usos de la oficina.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use notificaciones::api::{Evento, Eventos};
use nucleo::{ErrorPersistencia, IdEmpresa};
use serde_json::{Value, json};

use super::puertos::{DireccionesDePedidos, Oficina, PropuestaDeOficina, UsosDeOficinas};
use super::{CasosDeUso, ErrorEnvios, MODULO, TEMA};
use crate::dominio::{Guardada, Lugar, OficinaParaContar, absorbe, contar, frases_de_reclamo, renovar};

/// Lo que dejó una revisión de las oficinas de una empresa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RevisionDeOficinas {
    /// Los pedidos guardados que se reclaman en una oficina.
    pub pedidos: u32,
    /// Cuántos de ellos van a una oficina de la lista.
    pub en_la_lista: u32,
    /// Las propuestas a la vista (sin descartar).
    pub propuestas: u32,
    /// Si cambió algún uso o alguna propuesta (entonces las pantallas abiertas de la empresa recargan).
    pub hubo_cambios: bool,
}

/// ENV-09 · Cuenta los usos de las oficinas de la empresa y renueva sus propuestas, en la transacción del llamador.
pub(crate) async fn revisar<C: Send>(
    usos: &dyn UsosDeOficinas<C>,
    direcciones: &dyn DireccionesDePedidos<C>,
    eventos: &dyn Eventos<C>,
    c: &mut C,
    empresa: IdEmpresa,
) -> Result<RevisionDeOficinas, ErrorPersistencia> {
    let encontradas = direcciones.direcciones(c, empresa, &frases_de_reclamo()).await?;
    let oficinas = usos.oficinas_para_contar(c, empresa).await?;
    let conteo = contar(&oficinas, &encontradas);
    let mut cambios = if conteo.usos.is_empty() {
        0
    } else {
        usos.guardar_usos(c, empresa, &conteo.usos).await?
    };
    let guardadas = usos.propuestas(c, empresa).await?;
    let claves: Vec<Guardada<'_>> = guardadas
        .iter()
        .map(|p| Guardada {
            id: p.id,
            clave: &p.clave,
            descartada: p.descartada,
        })
        .collect();
    let renovacion = renovar(conteo.sin_oficina, &claves);
    if !renovacion.guardar.is_empty() {
        cambios += usos.guardar_propuestas(c, empresa, &renovacion.guardar).await?;
    }
    if !renovacion.borrar.is_empty() {
        cambios += usos.borrar_propuestas(c, empresa, &renovacion.borrar).await?;
    }
    if cambios > 0 {
        let evento = Evento {
            empresa: Some(empresa.valor()),
            tema: TEMA,
        };
        eventos.publicar(c, evento).await?;
    }
    Ok(RevisionDeOficinas {
        pedidos: conteo.pedidos,
        en_la_lista: conteo.en_la_lista,
        propuestas: renovacion.a_la_vista,
        hubo_cambios: cambios > 0,
    })
}

/// Sin la dirección: sale de los pedidos y, si alguien escribió ahí la del cliente (justo lo que se descarta), sería
/// un dato personal en la auditoría, que no se borra con los pedidos.
fn para_auditoria(p: &PropuestaDeOficina) -> Value {
    json!({
        "departamento": p.departamento,
        "ciudad": p.ciudad,
        "municipio": p.municipio.as_ref().map(|m| &m.codigo),
        "transportadora": p.transportadora.as_ref().map(|t| &t.nombre),
        "pedidos": p.pedidos,
    })
}

fn lugar_de(p: &PropuestaDeOficina) -> Lugar<'_> {
    Lugar {
        municipio: p.municipio.as_ref().map(|m| m.id),
        departamento: &p.departamento,
        ciudad: &p.ciudad,
    }
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-09 · Las propuestas a la vista (sin descartar), de la de más pedidos a la de menos.
    pub(crate) async fn propuestas_de_oficinas(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<PropuestaDeOficina>, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self.usos.propuestas(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista.into_iter().filter(|p| !p.descartada).collect())
    }

    /// ENV-09 · Revisa ahora los pedidos de la empresa: lo mismo que hace el worker cada hora.
    pub(crate) async fn revisar_oficinas(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<RevisionDeOficinas, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let revision = revisar(
            self.usos.as_ref(),
            self.direcciones.as_ref(),
            self.eventos.as_ref(),
            &mut c,
            actor.empresa,
        )
        .await?;
        self.transacciones.confirmar(c).await?;
        Ok(revision)
    }

    /// ENV-09 · Descarta una propuesta: no se vuelve a proponer mientras algún pedido tenga esa dirección.
    pub(crate) async fn descartar_propuesta(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let propuesta = self
            .usos
            .propuesta(&mut c, actor.empresa, id)
            .await?
            .filter(|p| !p.descartada)
            .ok_or(ErrorEnvios::PropuestaNoEncontrada)?;
        if !self
            .usos
            .descartar_propuesta(&mut c, actor.empresa, id, actor.usuario)
            .await?
        {
            return Err(ErrorEnvios::PropuestaNoEncontrada);
        }
        let entrada =
            EntradaAuditoria::nueva(MODULO, "oficina_propuesta.descartada", "oficina_propuesta", id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(para_auditoria(&propuesta));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// Una oficina recién agregada o editada se queda con las propuestas de su dirección (también las
    /// descartadas): se borran y sus pedidos pasan a ser usos suyos. Devuelve cuántas eran.
    pub(super) async fn absorber_propuestas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        oficina: &Oficina,
    ) -> Result<usize, ErrorEnvios> {
        let la_oficina = OficinaParaContar {
            id: oficina.id,
            municipio: oficina.municipio.as_ref().map(|m| m.id),
            departamento: oficina.departamento.clone(),
            ciudad: oficina.ciudad.clone(),
            direccion: oficina.direccion.clone(),
        };
        let suyas: Vec<PropuestaDeOficina> = self
            .usos
            .propuestas(c, empresa)
            .await?
            .into_iter()
            .filter(|p| absorbe(&la_oficina, &lugar_de(p), &p.direccion))
            .collect();
        if suyas.is_empty() {
            return Ok(0);
        }
        let ids: Vec<i64> = suyas.iter().map(|p| p.id).collect();
        self.usos.borrar_propuestas(c, empresa, &ids).await?;
        let pedidos = suyas.iter().map(|p| p.pedidos).sum();
        self.usos.sumar_usos(c, empresa, oficina.id, pedidos).await?;
        Ok(suyas.len())
    }
}
