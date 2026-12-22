//! ENV-01 y ENV-02: la transportadora recomendada por ciudad y producto de cada empresa. Cada ciudad tiene
//! la suya, para todos los productos menos los que van con otra allí (o ninguna: solo la de algunos). Todos los miembros la consultan; con
//! `editar_envios` se agrega, se edita y se borra (la ciudad completa, con sus productos). El municipio se
//! reconoce por el nombre de la ciudad (sin departamento: un alias o el único municipio con ese nombre).

use std::collections::HashSet;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use nucleo::ErrorDeCampo;
use serde_json::{Value, json};

use super::puertos::{Guardado, ProductoResumen, Recomendacion};
use super::{CasosDeUso, Elegida, ErrorEnvios, MODULO};
use crate::dominio::{DatosRecomendacion, IdTransportadora, Pais, campo_por_producto};

fn para_auditoria(r: &Recomendacion) -> Value {
    let por_producto: Vec<Value> = r
        .por_producto
        .iter()
        .map(|p| {
            json!({
                "productos": p.productos.iter().map(|x| &x.nombre).collect::<Vec<_>>(),
                "transportadora": p.transportadora.nombre,
                "alterna": p.alterna.as_ref().map(|a| &a.nombre),
                "nota": p.nota,
            })
        })
        .collect();
    json!({
        "ciudad": r.ciudad,
        "municipio": r.municipio.as_ref().map(|m| &m.codigo),
        "transportadora": r.transportadora.as_ref().map(|t| &t.nombre),
        "alterna": r.alterna.as_ref().map(|a| &a.nombre),
        "nota": r.nota,
        "por_producto": por_producto,
    })
}

fn elegidas(datos: &DatosRecomendacion) -> Vec<Elegida> {
    let mut elegidas: Vec<Elegida> = datos
        .transportadora
        .map(|id| Elegida::nueva("transportadora_id", id))
        .into_iter()
        .collect();
    elegidas.extend(datos.alterna.map(|id| Elegida::nueva("alterna_id", id)));
    for (i, p) in datos.por_producto.iter().enumerate() {
        elegidas.push(Elegida::nueva(
            campo_por_producto(i, "transportadora_id"),
            p.transportadora,
        ));
        elegidas.extend(
            p.alterna
                .map(|id| Elegida::nueva(campo_por_producto(i, "alterna_id"), id)),
        );
    }
    elegidas
}

/// Las transportadoras que ya tiene la ciudad, la suya y las de sus productos: al editarla se conservan aunque ya
/// no se puedan elegir.
fn transportadoras_de(r: &Recomendacion) -> Vec<IdTransportadora> {
    r.transportadora
        .iter()
        .chain(&r.alterna)
        .chain(
            r.por_producto
                .iter()
                .flat_map(|p| std::iter::once(&p.transportadora).chain(&p.alterna)),
        )
        .map(|t| IdTransportadora::nuevo(t.id))
        .collect()
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-02 · Los productos que se pueden elegir en una ciudad, por nombre: los activos del país de las ciudades.
    pub(crate) async fn productos_para_elegir(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<ProductoResumen>, ErrorEnvios> {
        Self::exigir_edicion(actor)?;
        let pais = Pais::inicial();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self.productos.productos(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista
            .into_iter()
            .filter(|p| p.activo && p.pais == pais.codigo())
            .collect())
    }

    /// Los productos elegidos en una ciudad están en el catálogo, son del país de las ciudades y están activos. Uno
    /// que la ciudad ya tenía se acepta aunque se haya desactivado.
    async fn validar_productos(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        pais: &Pais,
        datos: &DatosRecomendacion,
        antes: Option<&Recomendacion>,
    ) -> Result<(), ErrorEnvios> {
        if datos.por_producto.is_empty() {
            return Ok(());
        }
        let ya_tenia: HashSet<i64> = antes
            .iter()
            .flat_map(|r| &r.por_producto)
            .flat_map(|p| &p.productos)
            .map(|p| p.id)
            .collect();
        let catalogo = self.productos.productos(c, actor.empresa).await?;
        let motivo = |id: &i64| match catalogo.iter().find(|p| p.id == *id) {
            None => Some("Uno de los productos ya no está en el catálogo: recarga y vuelve a elegir.".into()),
            Some(_) if ya_tenia.contains(id) => None,
            Some(p) if p.pais != pais.codigo() => Some(format!(
                "«{}» es de otro país: elige productos de Colombia.",
                p.nombre
            )),
            Some(p) if !p.activo => Some(format!("«{}» está desactivado: elige otro.", p.nombre)),
            Some(_) => None,
        };
        let errores: Vec<ErrorDeCampo> = datos
            .por_producto
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let mensaje: String = p.productos.iter().find_map(motivo)?;
                Some(ErrorDeCampo::nuevo(campo_por_producto(i, "productos"), mensaje))
            })
            .collect();
        if errores.is_empty() {
            Ok(())
        } else {
            Err(ErrorEnvios::Datos(errores))
        }
    }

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
        self.validar_productos(&mut c, actor, &pais, &datos, None).await?;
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

    /// ENV-02 · Editar una recomendación, con sus productos (los que no vienen vuelven a ir con la de la ciudad).
    /// `version` es la que se leyó: si otra persona la cambió, 409.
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
        self.validar_transportadoras(
            &mut c,
            actor.empresa,
            &pais,
            &elegidas(&datos),
            &transportadoras_de(&antes),
        )
        .await?;
        self.validar_productos(&mut c, actor, &pais, &datos, Some(&antes))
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

    /// ENV-02 · Borrar una recomendación, con las de sus productos.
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
