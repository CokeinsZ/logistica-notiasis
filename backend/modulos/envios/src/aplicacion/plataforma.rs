//! ENV-05 y ENV-06: la superadministración mantiene los catálogos compartidos. Las transportadoras de
//! cada país, con su enlace de rastreo y sus alias, y los alias de las ciudades que no se reconocen
//! (cómo las escriben Dropi o las personas). La ruta ya exige ser superadministrador; el caso de uso
//! lo vuelve a comprobar porque reconocer ciudades corre en modo plataforma, sin el filtro por empresa.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::SesionActiva;
use nucleo::{Alcance, ErrorDeCampo, texto};
use serde_json::{Value, json};

use super::puertos::{AliasMunicipio, CiudadSinReconocer};
use super::{CasosDeUso, ErrorEnvios, MODULO, pais_o_inicial};
use crate::dominio::{DatosTransportadora, IdTransportadora, Pais, Transportadora};

fn exigir_superadministrador(sesion: &SesionActiva) -> Result<(), ErrorEnvios> {
    if sesion.es_superadministrador {
        Ok(())
    } else {
        Err(ErrorEnvios::SinPermiso)
    }
}

fn transportadora_para_auditoria(t: &Transportadora) -> Value {
    json!({
        "pais": t.pais.codigo(),
        "nombre": t.nombre,
        "url_rastreo": t.url_rastreo,
        "activa": t.activa,
        "alias": t.alias,
    })
}

fn alias_para_auditoria(a: &AliasMunicipio) -> Value {
    json!({
        "pais": a.pais,
        "departamento": a.departamento,
        "ciudad": a.ciudad,
        "municipio": a.municipio.codigo,
    })
}

/// Departamento y ciudad de un alias, como los escribe la superadministración (la base los guarda
/// normalizados).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CiudadEscrita {
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
}

impl CiudadEscrita {
    pub(crate) fn nueva(departamento: Option<&str>, ciudad: &str) -> Result<Self, ErrorEnvios> {
        let mut errores = Vec::new();
        let departamento = texto::opcional(
            "departamento",
            departamento,
            60,
            "El departamento puede tener hasta 60 caracteres.",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let ciudad = texto::obligatorio(
            "ciudad",
            ciudad,
            2..=80,
            "Escribe la ciudad (de 2 a 80 caracteres).",
        )
        .map_err(|e| errores.push(e))
        .ok();
        match (departamento, ciudad) {
            (Some(departamento), Some(ciudad)) if errores.is_empty() => Ok(Self {
                departamento: departamento.unwrap_or_default(),
                ciudad,
            }),
            _ => Err(ErrorEnvios::Datos(errores)),
        }
    }
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-05 · Todas las transportadoras de todos los países, con las desactivadas y sus alias.
    pub(crate) async fn transportadoras_de_la_plataforma(
        &self,
        sesion: &SesionActiva,
    ) -> Result<Vec<Transportadora>, ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        self.transportadoras(None, true).await
    }

    /// ENV-05 · Agregar una transportadora a un país.
    pub(crate) async fn crear_transportadora(
        &self,
        sesion: &SesionActiva,
        pais: &str,
        datos: DatosTransportadora,
        ip: IpAddr,
    ) -> Result<Transportadora, ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        let pais = Pais::nuevo(pais).map_err(ErrorEnvios::de_campo)?;
        let mut c = self.transacciones.iniciar(Alcance::Global).await?;
        let id = self.catalogo.crear_transportadora(&mut c, &pais, &datos).await?;
        let creada = self.guardar_alias(&mut c, id, &datos.alias).await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "transportadora.creada", "transportadora", id.valor())
            .por(sesion.usuario)
            .desde(ip)
            .despues(transportadora_para_auditoria(&creada));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, None).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creada)
    }

    /// ENV-05 · Editar una transportadora: nombre, enlace de rastreo, si está activa y sus alias. El
    /// país no cambia (las recomendaciones de las empresas la nombran).
    pub(crate) async fn editar_transportadora(
        &self,
        sesion: &SesionActiva,
        id: i16,
        datos: DatosTransportadora,
        ip: IpAddr,
    ) -> Result<Transportadora, ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        let id = IdTransportadora::nuevo(id);
        let mut c = self.transacciones.iniciar(Alcance::Global).await?;
        let antes = self.una_transportadora(&mut c, id).await?;
        if !self.catalogo.editar_transportadora(&mut c, id, &datos).await? {
            return Err(ErrorEnvios::TransportadoraNoEncontrada);
        }
        let despues = self.guardar_alias(&mut c, id, &datos.alias).await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "transportadora.editada", "transportadora", id.valor())
            .por(sesion.usuario)
            .desde(ip)
            .antes(transportadora_para_auditoria(&antes))
            .despues(transportadora_para_auditoria(&despues));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, None).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    async fn una_transportadora(
        &self,
        c: &mut C,
        id: IdTransportadora,
    ) -> Result<Transportadora, ErrorEnvios> {
        self.catalogo
            .transportadoras(c, None, true)
            .await?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or(ErrorEnvios::TransportadoraNoEncontrada)
    }

    /// Reemplaza los alias; si alguno ya es de otra transportadora, nada se guarda (la transacción no
    /// se confirma) y se dice cuáles.
    async fn guardar_alias(
        &self,
        c: &mut C,
        id: IdTransportadora,
        alias: &[String],
    ) -> Result<Transportadora, ErrorEnvios> {
        let repetidos = self.catalogo.reemplazar_alias(c, id, alias).await?;
        if !repetidos.is_empty() {
            return Err(ErrorEnvios::AliasRepetidos(repetidos));
        }
        self.una_transportadora(c, id).await
    }

    /// ENV-06 · Los alias de ciudades de un país (sin país, Colombia).
    pub(crate) async fn alias_de_municipios(
        &self,
        sesion: &SesionActiva,
        pais: Option<&str>,
    ) -> Result<Vec<AliasMunicipio>, ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        let pais = pais_o_inicial(pais)?;
        let mut c = self.transacciones.iniciar(Alcance::Global).await?;
        let lista = self.catalogo.alias_de_municipios(&mut c, &pais).await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    /// ENV-06 · Decir a qué municipio corresponde una ciudad escrita de otra forma. Después se vuelven
    /// a reconocer las recomendaciones y oficinas sin municipio de todas las empresas: devuelve el
    /// alias y cuántas se reconocieron.
    pub(crate) async fn guardar_alias_municipio(
        &self,
        sesion: &SesionActiva,
        pais: &str,
        escrita: CiudadEscrita,
        municipio: i32,
        ip: IpAddr,
    ) -> Result<(AliasMunicipio, u64), ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        let pais = Pais::nuevo(pais).map_err(ErrorEnvios::de_campo)?;
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        if self.catalogo.municipio(&mut c, &pais, municipio).await?.is_none() {
            return Err(ErrorEnvios::de_campo(ErrorDeCampo::nuevo(
                "municipio_id",
                "Ese municipio no existe en ese país.",
            )));
        }
        let alias = self
            .catalogo
            .guardar_alias_municipio(
                &mut c,
                &pais,
                &escrita.departamento,
                &escrita.ciudad,
                municipio,
                sesion.usuario,
            )
            .await?;
        // Las recomendaciones y oficinas son del país inicial hasta que la fase 4 les dé país.
        let reconocidas = if pais == Pais::inicial() {
            self.catalogo.reconocer_ciudades(&mut c, &pais).await?
        } else {
            0
        };
        let entrada = EntradaAuditoria::nueva(
            MODULO,
            "municipio.alias_guardado",
            "municipio",
            alias.municipio.id,
        )
        .por(sesion.usuario)
        .desde(ip)
        .despues(alias_para_auditoria(&alias));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, None).await?;
        self.transacciones.confirmar(c).await?;
        Ok((alias, reconocidas))
    }

    /// ENV-06 · Quitar un alias. Lo que ya se reconoció con él no cambia.
    pub(crate) async fn borrar_alias_municipio(
        &self,
        sesion: &SesionActiva,
        pais: &str,
        escrita: CiudadEscrita,
        ip: IpAddr,
    ) -> Result<(), ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        let pais = Pais::nuevo(pais).map_err(ErrorEnvios::de_campo)?;
        let mut c = self.transacciones.iniciar(Alcance::Global).await?;
        let borrado = self
            .catalogo
            .borrar_alias_municipio(&mut c, &pais, &escrita.departamento, &escrita.ciudad)
            .await?
            .ok_or(ErrorEnvios::AliasNoEncontrado)?;
        let entrada = EntradaAuditoria::nueva(
            MODULO,
            "municipio.alias_borrado",
            "municipio",
            borrado.municipio.id,
        )
        .por(sesion.usuario)
        .desde(ip)
        .antes(alias_para_auditoria(&borrado));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, None).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// ENV-06 · Ciudades escritas en recomendaciones u oficinas (de todas las empresas) que no
    /// corresponden a ningún municipio. Las de los pedidos de Dropi se suman en la fase 4.
    pub(crate) async fn ciudades_sin_reconocer(
        &self,
        sesion: &SesionActiva,
    ) -> Result<Vec<CiudadSinReconocer>, ErrorEnvios> {
        exigir_superadministrador(sesion)?;
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let lista = self.catalogo.ciudades_sin_reconocer(&mut c).await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }
}
