//! COR-01 y COR-02 · Tomar cortes: la foto de los números de la plataforma y, en los de gestión, una fila por
//! persona, de todas las tiendas y de cada una (para verlos con una tienda elegida). Lo usan el worker (los
//! programados, [`tomar_programados`]) y el caso de uso del corte manual.

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use notificaciones::api::{Evento, Eventos};
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use super::puertos::{AjustesDeLaEmpresa, NuevoCorte, PedidosAhora, RepositorioCortes};
use crate::api::Equipo;
use crate::dominio::{GestionDelDia, Plataforma, SalidaDelDia, Semaforo, Tipo, filas_de_gestion, que_toca};

fn contar(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Los números de la plataforma (como `tomarCortes_`): los pendientes con su semáforo, lo creado hoy, lo que va en
/// cada grupo, lo entregado y devuelto hoy y las salidas de pendiente de hoy.
pub(crate) fn plataforma(p: &PedidosAhora, hoy: Date, salidas: &[SalidaDelDia]) -> Plataforma {
    let semaforo = Semaforo::de(hoy, &p.pendientes_por_dia);
    Plataforma {
        pendientes: semaforo.total(),
        semaforo,
        creados_dia: p.creados_dia,
        confirmados_de_creados: p
            .creados_dia
            .saturating_sub(p.creados_pendientes + p.creados_cancelados),
        cancelados_de_creados: p.creados_cancelados,
        por_despachar: p.por_despachar,
        en_camino: p.en_camino,
        en_oficina: p.en_oficina,
        novedad: p.novedad,
        entregados_dia: p.entregados_dia,
        devoluciones_dia: p.devoluciones_dia,
        confirmados_dia: contar(salidas.iter().filter(|s| s.confirmado).count()),
        cancelados_dia: contar(salidas.iter().filter(|s| !s.confirmado).count()),
    }
}

/// Toma los cortes de `tipos` (con su hora programada, o `None` si lo pide una persona) con la misma foto de la
/// plataforma. Devuelve los IDs de los que guardó (un programado que ya estaba no se repite).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn tomar<C: Send>(
    repositorio: &dyn RepositorioCortes<C>,
    equipo: &dyn Equipo<C>,
    c: &mut C,
    empresa: IdEmpresa,
    fecha: Date,
    tomado_en: Timestamp,
    tipos: &[(Tipo, Option<Time>)],
    tomado_por: Option<IdUsuario>,
) -> Result<Vec<i64>, ErrorPersistencia> {
    let pedidos = repositorio.pedidos_ahora(c, empresa, fecha).await?;
    // Lo «del corte» es lo que pasó después del corte de gestión anterior de hoy.
    let desde = repositorio.ultimo_de_gestion(c, empresa, fecha).await?;
    let salidas = repositorio.salidas_del_dia(c, empresa, fecha, desde).await?;
    let plataforma = plataforma(&pedidos, fecha, &salidas);
    let mut ids = Vec::new();
    for &(tipo, hora_programada) in tipos {
        let (filas, por_tienda) = match tipo {
            Tipo::Gestion => {
                let gestiones = repositorio.gestiones_del_dia(c, empresa, fecha, desde).await?;
                let quienes: Vec<IdUsuario> = equipo
                    .quienes_gestionan(c, empresa)
                    .await?
                    .into_iter()
                    .map(|(u, _)| u)
                    .collect();
                let mut por_tienda = Vec::new();
                for tienda in repositorio.tiendas(c, empresa).await? {
                    let de_la_tienda: Vec<GestionDelDia> = gestiones
                        .iter()
                        .filter(|g| g.tienda == Some(tienda))
                        .cloned()
                        .collect();
                    let sus_salidas: Vec<SalidaDelDia> = salidas
                        .iter()
                        .filter(|s| s.tienda == Some(tienda))
                        .copied()
                        .collect();
                    por_tienda.push((tienda, filas_de_gestion(&quienes, &de_la_tienda, &sus_salidas)));
                }
                (filas_de_gestion(&quienes, &gestiones, &salidas), por_tienda)
            }
            Tipo::Plataforma => (Vec::new(), Vec::new()),
        };
        let corte = NuevoCorte {
            tipo,
            fecha,
            hora_programada,
            tomado_en,
            tomado_por,
            plataforma,
            filas,
            por_tienda,
        };
        if let Some(id) = repositorio.guardar(c, empresa, &corte).await? {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// COR-01 · Los cortes programados que tocan ahora en la empresa, en su zona: por tipo, la última hora que ya
/// pasó si no se ha tomado. Devuelve cuántos tomó y avisa a las pantallas abiertas.
pub(crate) async fn tomar_programados<C: Send>(
    repositorio: &dyn RepositorioCortes<C>,
    ajustes: &dyn AjustesDeLaEmpresa<C>,
    equipo: &dyn Equipo<C>,
    eventos: &dyn Eventos<C>,
    c: &mut C,
    empresa: IdEmpresa,
    ahora: Timestamp,
) -> Result<u32, ErrorPersistencia> {
    let local = ajustes.zona(c, empresa).await?.to_datetime(ahora);
    let (hoy, hora) = (local.date(), local.time());
    let horas = repositorio.horas(c, empresa).await?;
    let tomadas = repositorio.tomadas(c, empresa, hoy).await?;
    let tocan: Vec<(Tipo, Option<Time>)> = Tipo::TODOS
        .into_iter()
        .filter_map(|tipo| {
            let ya: Vec<Time> = tomadas
                .iter()
                .filter(|(t, _)| *t == tipo)
                .map(|(_, h)| *h)
                .collect();
            que_toca(horas.de(tipo), &ya, hora).map(|h| (tipo, Some(h)))
        })
        .collect();
    if tocan.is_empty() {
        return Ok(0);
    }
    let ids = tomar(repositorio, equipo, c, empresa, hoy, ahora, &tocan, None).await?;
    if !ids.is_empty() {
        eventos
            .publicar(
                c,
                Evento {
                    empresa: Some(empresa.valor()),
                    tema: "cortes",
                },
            )
            .await?;
    }
    Ok(contar(ids.len()))
}
