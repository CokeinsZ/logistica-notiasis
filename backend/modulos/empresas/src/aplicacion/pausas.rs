//! EMP-21 · Las pausas activas: un administrador las programa a quienes confirman (fecha, hora y duración), las ve y
//! las cancela. Mientras una dura, esa persona no trabaja en la empresa (ver [`super::AccesoAEmpresa`]).

use std::collections::HashMap;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Rol};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use nucleo::{ErrorDeCampo, IdUsuario};
use serde_json::{Value, json};

use super::puertos::Pausa;
use super::{CasosDeUso, ErrorEmpresas, MODULO};
use crate::dominio::EstadoMiembro;
use crate::dominio::pausa::{DatosPausa, se_cruzan};

/// Tema de los cambios en vivo: las pantallas abiertas de la empresa recargan las pausas (y quien confirma, su
/// pausa en el selector).
const TEMA: &str = "pausas";

/// Las pausas de la empresa que no han terminado, con lo que se necesita para mostrarlas: la zona de la empresa (la
/// de la fecha y la hora) y el momento en que se leyeron (para saber cuáles están en curso).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PausasDeLaEmpresa {
    pub(crate) pausas: Vec<Pausa>,
    pub(crate) zona: TimeZone,
    pub(crate) ahora: Timestamp,
}

/// «2026-12-17 de 15:00 a 15:15», en la zona de la empresa.
fn cuando(zona: &TimeZone, inicio: Timestamp, fin: Timestamp) -> String {
    let (inicio, fin) = (zona.to_datetime(inicio), zona.to_datetime(fin));
    let hasta = if fin.date() == inicio.date() {
        fin.strftime("%H:%M").to_string()
    } else {
        fin.strftime("%Y-%m-%d %H:%M").to_string()
    };
    format!("{} de {} a {hasta}", inicio.date(), inicio.strftime("%H:%M"))
}

fn para_auditoria(p: &Pausa, zona: &TimeZone) -> Value {
    json!({
        "usuario": p.usuario.valor(),
        "nombre": p.nombre,
        "inicio": p.inicio.to_string(),
        "fin": p.fin.to_string(),
        "cuando": cuando(zona, p.inicio, p.fin),
        "minutos": p.fin.duration_since(p.inicio).as_mins(),
    })
}

impl<C: Send> CasosDeUso<C> {
    /// EMP-21 · Las pausas en curso y programadas de la empresa, por inicio. Solo el administrador.
    pub(crate) async fn pausas(&self, actor: &ActorDeEmpresa) -> Result<PausasDeLaEmpresa, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let zona = self.repositorio.zona(&mut c, actor.empresa).await?;
        let pausas = self.repositorio.pausas(&mut c, actor.empresa, ahora).await?;
        self.transacciones.confirmar(c).await?;
        Ok(PausasDeLaEmpresa { pausas, zona, ahora })
    }

    /// EMP-21 · Programa la misma pausa a unas personas que confirman (activas en la empresa). Ninguna puede tener
    /// otra que se cruce. Solo el administrador; queda en la auditoría (una entrada por persona).
    pub(crate) async fn programar_pausas(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosPausa,
        ip: IpAddr,
    ) -> Result<PausasDeLaEmpresa, ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let zona = self.repositorio.zona(&mut c, actor.empresa).await?;
        let (inicio, fin) = datos.intervalo(&zona, ahora).map_err(ErrorEmpresas::de_campo)?;
        let miembros: HashMap<IdUsuario, (String, Rol, EstadoMiembro)> = self
            .repositorio
            .miembros(&mut c, actor.empresa)
            .await?
            .into_iter()
            .map(|(m, _)| (m.usuario, (m.nombre_visible, m.rol, m.estado)))
            .collect();
        let mut errores = Vec::new();
        for usuario in &datos.usuarios {
            let mensaje = match miembros.get(usuario) {
                None => {
                    Some("Una de las personas ya no está en el equipo: recarga y vuelve a elegir.".to_owned())
                }
                Some((nombre, Rol::Administrador, _)) => Some(format!(
                    "{nombre} es administrador: las pausas activas son para quienes confirman."
                )),
                Some((nombre, _, estado)) if *estado != EstadoMiembro::Activo => {
                    Some(format!("{nombre} no está activo en la empresa."))
                }
                Some(_) => None,
            };
            if let Some(mensaje) = mensaje {
                errores.push(ErrorDeCampo::nuevo("usuarios", mensaje));
            }
        }
        if errores.is_empty() {
            let cruzadas = self
                .repositorio
                .pausas_que_se_cruzan(&mut c, actor.empresa, &datos.usuarios, inicio, fin)
                .await?;
            errores.extend(
                cruzadas
                    .iter()
                    .filter(|p| se_cruzan((p.inicio, p.fin), (inicio, fin)))
                    .map(|p| {
                        ErrorDeCampo::nuevo(
                            "usuarios",
                            format!(
                                "{} ya tiene una pausa que se cruza con esta: el {}.",
                                p.nombre,
                                cuando(&zona, p.inicio, p.fin)
                            ),
                        )
                    }),
            );
        }
        if !errores.is_empty() {
            return Err(ErrorEmpresas::Datos(errores));
        }
        let mut creadas = Vec::with_capacity(datos.usuarios.len());
        for usuario in &datos.usuarios {
            let id = self
                .repositorio
                .crear_pausa(&mut c, actor.empresa, *usuario, (inicio, fin), actor.usuario)
                .await?;
            let nombre = miembros
                .get(usuario)
                .map(|(n, _, _)| n.clone())
                .unwrap_or_default();
            let pausa = Pausa {
                id,
                usuario: *usuario,
                nombre,
                inicio,
                fin,
                creada_por: actor.usuario,
            };
            let entrada = EntradaAuditoria::nueva(MODULO, "pausa.programada", "pausa", id)
                .en_empresa(actor.empresa)
                .por(actor.usuario)
                .desde(ip)
                .despues(para_auditoria(&pausa, &zona));
            self.auditar(&mut c, entrada).await?;
            creadas.push(pausa);
        }
        self.avisar_cambio(&mut c, Some(actor.empresa), TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(PausasDeLaEmpresa {
            pausas: creadas,
            zona,
            ahora,
        })
    }

    /// EMP-21 · Cancela una pausa programada o termina ya la que está en curso: la persona vuelve a trabajar. Solo el
    /// administrador; queda en la auditoría.
    pub(crate) async fn cancelar_pausa(
        &self,
        actor: &ActorDeEmpresa,
        pausa: i64,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        Self::exigir_administrador(actor)?;
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let zona = self.repositorio.zona(&mut c, actor.empresa).await?;
        let borrada = self
            .repositorio
            .borrar_pausa(&mut c, actor.empresa, pausa, ahora)
            .await?
            .ok_or(ErrorEmpresas::PausaNoEncontrada)?;
        let accion = if borrada.inicio <= ahora {
            "pausa.terminada"
        } else {
            "pausa.cancelada"
        };
        let entrada = EntradaAuditoria::nueva(MODULO, accion, "pausa", pausa)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&borrada, &zona));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, Some(actor.empresa), TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
