//! NOV-01 · Los motivos de novedad de la empresa (fase 12): los edita un administrador, como los grupos de los estados.
//! Cada cambio vuelve a clasificar las novedades con las reglas nuevas y queda en la auditoría (sin textos de
//! novedades: pueden traer datos del cliente). Los textos que ninguna regla reconoce también los ve solo un
//! administrador (que ve los datos de los clientes).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use notificaciones::api::Evento;
use nucleo::ErrorDeCampo;
use serde_json::json;

use super::puertos::{MotivoDeNovedad, TextoSinMotivo};
use super::{CasosDeUso, ErrorPedidos, MODULO, TEMA};
use crate::dominio::novedades::{MotivoValido, validar_motivo};

/// Cuántos textos sin motivo se muestran.
pub(crate) const TEXTOS_SIN_MOTIVO: u32 = 30;
/// Cuántos motivos puede tener una empresa.
pub(crate) const MAXIMO_DE_MOTIVOS: usize = 40;

fn validar(nombre: &str, palabras: &[String]) -> Result<MotivoValido, ErrorPedidos> {
    validar_motivo(nombre, palabras)
        .map_err(|e| ErrorPedidos::Datos(vec![ErrorDeCampo::nuevo(e.campo, e.mensaje)]))
}

fn para_auditoria(m: &MotivoDeNovedad) -> serde_json::Value {
    json!({ "nombre": m.nombre, "palabras": m.palabras, "orden": m.orden })
}

impl<C: Send> CasosDeUso<C> {
    /// NOV-01 · Los motivos de novedad, por su orden, con cuántas novedades tiene cada uno.
    pub(crate) async fn motivos_de_novedad(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<MotivoDeNovedad>, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let motivos = self.motivos.motivos(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(motivos)
    }

    /// NOV-01 · Los textos de novedad que ninguna regla reconoce y se repiten, para armar las reglas. Solo para un
    /// administrador: el texto lo escribe el mensajero y puede traer el nombre del cliente.
    pub(crate) async fn textos_sin_motivo(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<TextoSinMotivo>, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let textos = self
            .motivos
            .textos_sin_motivo(&mut c, actor.empresa, TEXTOS_SIN_MOTIVO)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(textos)
    }

    /// NOV-01 · Un motivo nuevo, al final de la lista.
    pub(crate) async fn crear_motivo_de_novedad(
        &self,
        actor: &ActorDeEmpresa,
        nombre: &str,
        palabras: &[String],
        ip: IpAddr,
    ) -> Result<MotivoDeNovedad, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let motivo = validar(nombre, palabras)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if self.motivos.motivos(&mut c, actor.empresa).await?.len() >= MAXIMO_DE_MOTIVOS {
            return Err(ErrorPedidos::Datos(vec![ErrorDeCampo::nuevo(
                "nombre",
                "Puedes tener hasta 40 motivos de novedad.",
            )]));
        }
        let id = self.motivos.crear(&mut c, actor.empresa, &motivo).await?;
        let creado = self
            .motivos
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::MotivoNoEncontrado)?;
        self.terminar_cambio(
            &mut c,
            actor,
            "motivo_novedad.creado",
            id,
            None,
            Some(&creado),
            ip,
        )
        .await?;
        let creado = self
            .motivos
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::MotivoNoEncontrado)?;
        self.transacciones.confirmar(c).await?;
        Ok(creado)
    }

    /// NOV-01 · Cambia el nombre y las palabras de un motivo (con la `version` que se leyó).
    pub(crate) async fn editar_motivo_de_novedad(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        nombre: &str,
        palabras: &[String],
        ip: IpAddr,
    ) -> Result<MotivoDeNovedad, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let motivo = validar(nombre, palabras)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .motivos
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::MotivoNoEncontrado)?;
        if !self
            .motivos
            .actualizar(&mut c, actor.empresa, id, version, &motivo)
            .await?
        {
            return Err(ErrorPedidos::Cambiado);
        }
        let despues = self
            .motivos
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::MotivoNoEncontrado)?;
        self.terminar_cambio(
            &mut c,
            actor,
            "motivo_novedad.editado",
            id,
            Some(&antes),
            Some(&despues),
            ip,
        )
        .await?;
        let despues = self
            .motivos
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::MotivoNoEncontrado)?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// NOV-01 · Borra un motivo: sus novedades pasan al siguiente que las reconozca, o quedan sin motivo.
    pub(crate) async fn borrar_motivo_de_novedad(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .motivos
            .motivo(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::MotivoNoEncontrado)?;
        if !self.motivos.borrar(&mut c, actor.empresa, id).await? {
            return Err(ErrorPedidos::MotivoNoEncontrado);
        }
        self.terminar_cambio(
            &mut c,
            actor,
            "motivo_novedad.borrado",
            id,
            Some(&antes),
            None,
            ip,
        )
        .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// NOV-01 · Pone los motivos en otro orden (el primero que reconoce un texto decide). `ids` trae todos los de la
    /// empresa, en el orden nuevo.
    pub(crate) async fn ordenar_motivos_de_novedad(
        &self,
        actor: &ActorDeEmpresa,
        ids: &[i64],
        ip: IpAddr,
    ) -> Result<Vec<MotivoDeNovedad>, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self.motivos.motivos(&mut c, actor.empresa).await?;
        if !self.motivos.ordenar(&mut c, actor.empresa, ids).await? {
            return Err(ErrorPedidos::Cambiado);
        }
        self.motivos.reclasificar(&mut c, actor.empresa).await?;
        let despues = self.motivos.motivos(&mut c, actor.empresa).await?;
        let nombres = |m: &[MotivoDeNovedad]| m.iter().map(|x| x.nombre.clone()).collect::<Vec<_>>();
        let entrada = EntradaAuditoria::nueva(MODULO, "motivo_novedad.ordenados", "motivo_novedad", 0)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(json!({ "orden": nombres(&antes) }))
            .despues(json!({ "orden": nombres(&despues) }));
        self.auditoria.registrar(&mut c, entrada).await?;
        self.avisar(&mut c, actor).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// Después de cambiar un motivo: vuelve a clasificar las novedades, lo deja en la auditoría y avisa a las pantallas.
    #[allow(clippy::too_many_arguments)]
    async fn terminar_cambio(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        accion: &'static str,
        id: i64,
        antes: Option<&MotivoDeNovedad>,
        despues: Option<&MotivoDeNovedad>,
        ip: IpAddr,
    ) -> Result<(), ErrorPedidos> {
        self.motivos.reclasificar(c, actor.empresa).await?;
        let mut entrada = EntradaAuditoria::nueva(MODULO, accion, "motivo_novedad", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip);
        if let Some(m) = antes {
            entrada = entrada.antes(para_auditoria(m));
        }
        if let Some(m) = despues {
            entrada = entrada.despues(para_auditoria(m));
        }
        self.auditoria.registrar(c, entrada).await?;
        self.avisar(c, actor).await
    }

    async fn avisar(&self, c: &mut C, actor: &ActorDeEmpresa) -> Result<(), ErrorPedidos> {
        let evento = Evento {
            empresa: Some(actor.empresa.valor()),
            tema: TEMA,
        };
        self.eventos.publicar(c, evento).await?;
        Ok(())
    }
}
