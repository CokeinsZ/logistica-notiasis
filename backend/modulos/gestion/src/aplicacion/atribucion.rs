//! GES-08 · Atribución de cada salida de pendiente a quien la marcó. Funciones sobre los puertos: las usa la
//! sincronización por `api.rs` (en su transacción) y los casos de uso de las gestiones (marca tardía y
//! anulación).

use std::collections::HashMap;

use jiff::{Timestamp, ToSpan};
use nucleo::{ErrorPersistencia, IdEmpresa};

use super::puertos::{Atribucion, OtrosModulos, RepositorioGestion, Salida};
use crate::dominio::atribucion::{marca_a_atribuir, marca_sin, resultado_de_la_salida};
use crate::dominio::{Gestion, Pedido};

/// Hasta cuántas horas después de que Dropi sacó un pedido de pendiente se acepta su marca (si la salida quedó
/// sin marcar): quien confirma en dropi.co y marca un momento después no pierde su confirmación, pero nadie se
/// atribuye días después lo que Dropi canceló solo.
pub(crate) const HORAS_PARA_MARCAR_TARDE: i64 = 24;

/// Las salidas que trajo la sincronización: cada una a la última marca de su pedido, o sin marcar.
pub(crate) async fn atribuir_salidas<C: Send>(
    repositorio: &dyn RepositorioGestion<C>,
    otros: &dyn OtrosModulos<C>,
    c: &mut C,
    empresa: IdEmpresa,
    salidas: &[Salida],
) -> Result<(), ErrorPersistencia> {
    if salidas.is_empty() {
        return Ok(());
    }
    let zona = otros.ajustes(c, empresa).await?.zona;
    let mut pedidos: Vec<i64> = salidas.iter().map(|s| s.pedido).collect();
    pedidos.sort_unstable();
    pedidos.dedup();
    let mut por_pedido: HashMap<i64, Vec<Gestion>> = HashMap::new();
    for g in repositorio.gestiones(c, empresa, &pedidos).await? {
        por_pedido.entry(g.pedido).or_default().push(g);
    }
    let atribuciones: Vec<Atribucion> = salidas
        .iter()
        .map(|s| {
            let gestiones = por_pedido.get(&s.pedido).map(Vec::as_slice).unwrap_or_default();
            Atribucion {
                historial: s.historial,
                pedido: s.pedido,
                resultado: resultado_de_la_salida(&s.grupo),
                marca: marca_a_atribuir(gestiones).map(|g| (g.usuario, g.id)),
                ocurrido_en: s.ocurrido_en,
                fecha: zona.to_datetime(s.ocurrido_en).date(),
            }
        })
        .collect();
    repositorio.atribuir(c, empresa, &atribuciones).await
}

/// La salida que una marca tardía puede tomar: la última salida de pendiente del pedido, si quedó sin marcar
/// y fue hace menos de [`HORAS_PARA_MARCAR_TARDE`]. `None` si no hay ninguna que tomar.
pub(crate) async fn salida_sin_marcar<C: Send>(
    repositorio: &dyn RepositorioGestion<C>,
    otros: &dyn OtrosModulos<C>,
    c: &mut C,
    empresa: IdEmpresa,
    pedido: &Pedido,
    ahora: Timestamp,
) -> Result<Option<Salida>, ErrorPersistencia> {
    let Some(salida) = otros.ultima_salida(c, empresa, pedido.id).await? else {
        return Ok(None);
    };
    let limite = ahora
        .checked_sub(HORAS_PARA_MARCAR_TARDE.hours())
        .unwrap_or(Timestamp::MIN);
    if salida.ocurrido_en < limite {
        return Ok(None);
    }
    let sin_marcar = repositorio
        .atribucion(c, empresa, salida.historial)
        .await?
        .is_some_and(|a| a.marca.is_none());
    Ok(sin_marcar.then_some(salida))
}

/// Al anular una marca, sus salidas pasan a la marca que habrían tenido sin ella (o quedan sin marcar).
pub(crate) async fn reatribuir_sin<C: Send>(
    repositorio: &dyn RepositorioGestion<C>,
    c: &mut C,
    empresa: IdEmpresa,
    anulada: &Gestion,
) -> Result<(), ErrorPersistencia> {
    let atribuciones = repositorio.atribuciones_de(c, empresa, anulada.id).await?;
    if atribuciones.is_empty() {
        return Ok(());
    }
    let vigentes = repositorio.gestiones(c, empresa, &[anulada.pedido]).await?;
    let nueva = marca_sin(&vigentes, anulada).map(|g| (g.usuario, g.id));
    for a in atribuciones {
        repositorio
            .reatribuir(c, empresa, a.historial, nueva, false)
            .await?;
    }
    Ok(())
}
