//! ENV-09 · Los usos de las oficinas y las oficinas propuestas a partir de las direcciones de los pedidos (las
//! reglas, en `dominio/propuesta.rs`).
//!
//! - El worker revisa cada empresa una vez por hora ([`revisar`], por `api::revisar_oficinas`); quien edita envíos
//!   puede revisar en el momento.
//! - Las propuestas las ve y las descarta quien tiene `editar_envios`. Una descartada no se vuelve a proponer
//!   mientras algún pedido guardado tenga esa dirección.
//! - Una oficina que se agrega (o se edita) con la dirección de una propuesta se queda con ella: la propuesta se
//!   borra y sus pedidos pasan a ser usos de la oficina.
//! - Se agregan de una en una, con el formulario de la oficina, o varias a la vez tal como están propuestas
//!   ([`CasosDeUso::agregar_propuestas`]).

use std::collections::HashSet;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use notificaciones::api::{Evento, Eventos};
use nucleo::{ErrorDeCampo, ErrorPersistencia, IdEmpresa};
use serde_json::{Value, json};

use super::puertos::{DireccionesDePedidos, PropuestaDeOficina, UsosDeOficinas};
use super::{CasosDeUso, ErrorEnvios, MODULO, TEMA};
use crate::dominio::{
    DatosOficina, Guardada, Lugar, OficinaParaContar, Pais, absorbe, contar, cuerpo, frases_de_reclamo,
    renovar,
};

/// Cuántas propuestas se agregan de una vez.
pub(crate) const MAXIMO_POR_LOTE: usize = 500;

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

/// Una propuesta que no se agregó, y por qué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PropuestaOmitida {
    pub(crate) ciudad: String,
    pub(crate) direccion: String,
    pub(crate) motivo: String,
}

/// Lo que pasó al agregar varias propuestas. Entre las cuatro suman las que se pidieron.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PropuestasAgregadas {
    /// Las oficinas nuevas.
    pub(crate) agregadas: usize,
    /// Las que eran la dirección de otra de esas oficinas: quedaron en ella, con sus pedidos.
    pub(crate) unidas: usize,
    /// Las que ya no estaban: alguien las agregó o las descartó mientras tanto.
    pub(crate) ya_no_estaban: usize,
    pub(crate) omitidas: Vec<PropuestaOmitida>,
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

/// La oficina de una propuesta, como la llena el formulario: con su dirección tal como llega en los pedidos, en el
/// municipio reconocido o, si no, donde dice Dropi. Si no cabe en una oficina, por qué.
fn oficina_propuesta(p: &PropuestaDeOficina, transportadora: Option<i16>) -> Result<DatosOficina, String> {
    let (departamento, ciudad) = p.municipio.as_ref().map_or_else(
        || (p.departamento.as_str(), p.ciudad.as_str()),
        |m| (m.departamento.as_str(), m.nombre.as_str()),
    );
    DatosOficina::nuevos(
        Some(departamento),
        ciudad,
        &p.direccion,
        transportadora,
        None,
        true,
    )
    .map_err(|errores| {
        errores
            .into_iter()
            .map(|e| e.mensaje)
            .collect::<Vec<_>>()
            .join(" ")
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

    /// ENV-09 · Agrega de una vez las propuestas `ids` (las que la persona vio) como oficinas, cada una con su
    /// dirección, su ciudad y la transportadora que más la llevó, si se puede elegir (activa y de la lista de la
    /// empresa). Cada oficina se queda con los pedidos de su dirección. La que no cabe en una oficina se omite con el
    /// motivo; las demás se crean en una sola transacción, cada una con su auditoría, y las pantallas recargan una
    /// sola vez.
    pub(crate) async fn agregar_propuestas(
        &self,
        actor: &ActorDeEmpresa,
        ids: &[i64],
        ip: IpAddr,
    ) -> Result<PropuestasAgregadas, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let pedidas: HashSet<i64> = ids.iter().copied().collect();
        if pedidas.is_empty() || pedidas.len() > MAXIMO_POR_LOTE {
            return Err(ErrorEnvios::de_campo(ErrorDeCampo::nuevo(
                "propuestas",
                format!("Agrega de 1 a {MAXIMO_POR_LOTE} propuestas a la vez."),
            )));
        }
        let pais = Pais::inicial();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut quedan = self.usos.propuestas(&mut c, actor.empresa).await?;
        let mut elegidas: Vec<PropuestaDeOficina> = quedan
            .iter()
            .filter(|p| !p.descartada && pedidas.contains(&p.id))
            .cloned()
            .collect();
        // Primero las direcciones más cortas: la misma con algo más al final (el barrio que Dropi agrega) queda en
        // su oficina en vez de ser otra. Entre iguales, la de más pedidos (como vienen).
        elegidas.sort_by_key(|p| cuerpo(&p.direccion).chars().count());
        let se_eligen: HashSet<i16> = self
            .empresas
            .transportadoras_de_la_empresa(&mut c, actor.empresa)
            .await?
            .into_iter()
            .filter(|t| t.activa && t.pais == pais.codigo())
            .map(|t| t.id)
            .collect();
        let mut resultado = PropuestasAgregadas {
            ya_no_estaban: pedidas.len() - elegidas.len(),
            ..PropuestasAgregadas::default()
        };
        for p in elegidas {
            if !quedan.iter().any(|q| q.id == p.id) {
                resultado.unidas += 1;
                continue;
            }
            let transportadora = p
                .transportadora
                .as_ref()
                .map(|t| t.id)
                .filter(|id| se_eligen.contains(id));
            let datos = match oficina_propuesta(&p, transportadora) {
                Ok(datos) => datos,
                Err(motivo) => {
                    resultado.omitidas.push(PropuestaOmitida {
                        ciudad: p.ciudad,
                        direccion: p.direccion,
                        motivo,
                    });
                    continue;
                }
            };
            let municipio = match &p.municipio {
                Some(m) => Some(m.id),
                None => {
                    self.catalogo
                        .resolver_municipio(&mut c, &pais, &datos.departamento, &datos.ciudad)
                        .await?
                }
            };
            let (_, suyas) = self
                .registrar_oficina(&mut c, actor, &datos, municipio, &quedan, ip)
                .await?;
            quedan.retain(|q| !suyas.contains(&q.id));
            resultado.agregadas += 1;
        }
        if resultado.agregadas > 0 {
            self.avisar_cambio(&mut c, Some(actor.empresa)).await?;
        }
        self.transacciones.confirmar(c).await?;
        Ok(resultado)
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

    /// Una oficina recién agregada o editada se queda con las `propuestas` de su dirección (también las
    /// descartadas): se borran y sus pedidos pasan a ser usos suyos. Devuelve cuáles eran.
    pub(super) async fn absorber_propuestas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        oficina: &OficinaParaContar,
        propuestas: &[PropuestaDeOficina],
    ) -> Result<Vec<i64>, ErrorEnvios> {
        let suyas: Vec<&PropuestaDeOficina> = propuestas
            .iter()
            .filter(|p| absorbe(oficina, &lugar_de(p), &p.direccion))
            .collect();
        if suyas.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<i64> = suyas.iter().map(|p| p.id).collect();
        self.usos.borrar_propuestas(c, empresa, &ids).await?;
        let pedidos = suyas.iter().map(|p| p.pedidos).sum();
        self.usos.sumar_usos(c, empresa, oficina.id, pedidos).await?;
        Ok(ids)
    }
}
