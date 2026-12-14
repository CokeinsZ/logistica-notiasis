//! GES-09 y GES-12 · Lo que el worker avisa cada pocos minutos, empresa por empresa:
//!
//! - **Marca sin reflejar**: a quien marcó un pedido que Dropi sigue mostrando pendiente después de la espera
//!   de los ajustes («Pásalo en dropi.co»). Una vez por marca.
//! - **Programados de hoy**: desde el inicio del horario de día, a quien programó los pedidos de hoy. Una vez
//!   por persona y día.

use std::collections::{BTreeMap, HashMap};

use jiff::{Timestamp, ToSpan};
use notificaciones::api::{AvisoNuevo, Avisos, TipoAviso};
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use super::Momento;
use super::puertos::{OtrosModulos, RepositorioGestion};
use crate::dominio::mi_dia::HASTA_EL_DIA;
use crate::dominio::{Color, EstadoDeGestion, Gestion, Resultado};

/// Avisa lo que toque en la empresa. Devuelve a cuántas personas les avisó (aunque ya tuvieran el aviso: la
/// clave evita que se repita).
pub(crate) async fn avisar<C: Send>(
    repositorio: &dyn RepositorioGestion<C>,
    otros: &dyn OtrosModulos<C>,
    avisos: &dyn Avisos<C>,
    c: &mut C,
    empresa: IdEmpresa,
    ahora: Timestamp,
) -> Result<u32, ErrorPersistencia> {
    let ajustes = otros.ajustes(c, empresa).await?;
    let momento = Momento::en(ahora, &ajustes.zona);
    let mut nuevos = marcas_sin_reflejar(
        repositorio,
        otros,
        c,
        empresa,
        momento,
        i64::from(ajustes.minutos_espera_reflejo),
    )
    .await?;
    if momento.hora >= ajustes.horario_dia_inicio {
        nuevos.extend(programados_de_hoy(repositorio, otros, c, empresa, momento).await?);
    }
    let personas = u32::try_from(nuevos.len()).unwrap_or(u32::MAX);
    for aviso in nuevos {
        avisos.avisar(c, aviso).await?;
    }
    Ok(personas)
}

/// «Hace 1 hora y 5 minutos».
fn hace(minutos: i64) -> String {
    let (horas, minutos) = (minutos / 60, minutos % 60);
    let plural = |n: i64, palabra: &str| format!("{n} {palabra}{}", if n == 1 { "" } else { "s" });
    match (horas, minutos) {
        (0, m) => format!("hace {}", plural(m, "minuto")),
        (h, 0) => format!("hace {}", plural(h, "hora")),
        (h, m) => format!("hace {} y {}", plural(h, "hora"), plural(m, "minuto")),
    }
}

async fn marcas_sin_reflejar<C: Send>(
    repositorio: &dyn RepositorioGestion<C>,
    otros: &dyn OtrosModulos<C>,
    c: &mut C,
    empresa: IdEmpresa,
    momento: Momento,
    espera: i64,
) -> Result<Vec<AvisoNuevo>, ErrorPersistencia> {
    let marcados = repositorio.marcados(c, empresa).await?;
    if marcados.is_empty() {
        return Ok(Vec::new());
    }
    let pedidos: HashMap<i64, i64> = otros
        .pedidos(c, empresa, &marcados)
        .await?
        .into_iter()
        .filter(|p| p.pendiente())
        .map(|p| (p.id, p.id_externo))
        .collect();
    let ids: Vec<i64> = pedidos.keys().copied().collect();
    let mut por_pedido: HashMap<i64, Vec<Gestion>> = HashMap::new();
    for g in repositorio.gestiones(c, empresa, &ids).await? {
        por_pedido.entry(g.pedido).or_default().push(g);
    }
    let limite = momento
        .ahora
        .checked_sub(espera.minutes())
        .unwrap_or(Timestamp::MIN);
    let mut lista = Vec::new();
    for (pedido, gestiones) in por_pedido {
        let Some(marca) = EstadoDeGestion::de(&gestiones, momento.hoy).marca else {
            continue;
        };
        if marca.registrada_en > limite {
            continue;
        }
        let numero = pedidos.get(&pedido).copied().unwrap_or_default();
        let minutos = (momento.ahora.as_second() - marca.registrada_en.as_second()) / 60;
        let como = if marca.resultado == Resultado::Confirmado {
            "confirmado"
        } else {
            "cancelado"
        };
        lista.push(AvisoNuevo {
            empresa: Some(empresa),
            destinatarios: vec![marca.usuario],
            tipo: TipoAviso::MarcaSinReflejar,
            titulo: format!("Dropi aún no refleja el pedido {numero}"),
            detalle: Some(format!(
                "Lo marcaste {como} {}. Pásalo en dropi.co: está en «Por pasar a Dropi».",
                hace(minutos)
            )),
            enlace: Some("/app/por-pasar".into()),
            clave: Some(format!("marca_sin_reflejar:{}", marca.id)),
        });
    }
    lista.sort_by(|a, b| a.clave.cmp(&b.clave));
    Ok(lista)
}

async fn programados_de_hoy<C: Send>(
    repositorio: &dyn RepositorioGestion<C>,
    otros: &dyn OtrosModulos<C>,
    c: &mut C,
    empresa: IdEmpresa,
    momento: Momento,
) -> Result<Vec<AvisoNuevo>, ErrorPersistencia> {
    let programados = repositorio.programados_para(c, empresa, momento.hoy).await?;
    if programados.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = programados.iter().map(|(p, _)| *p).collect();
    // Solo los que están en Mi día: lo que pasó del «Día 7» espera en el apartado de Pedidos.
    let pendientes: Vec<i64> = otros
        .pedidos(c, empresa, &ids)
        .await?
        .into_iter()
        .filter(|p| p.pendiente() && Color::dias(p.fecha_creacion, momento.hoy) < HASTA_EL_DIA)
        .map(|p| p.id)
        .collect();
    let mut por_persona: BTreeMap<IdUsuario, u32> = BTreeMap::new();
    for (pedido, usuario) in programados {
        if pendientes.contains(&pedido) {
            *por_persona.entry(usuario).or_default() += 1;
        }
    }
    Ok(por_persona
        .into_iter()
        .map(|(usuario, cuantos)| AvisoNuevo {
            empresa: Some(empresa),
            destinatarios: vec![usuario],
            tipo: TipoAviso::ProgramadosHoy,
            titulo: if cuantos == 1 {
                "Tienes 1 pedido programado para hoy".into()
            } else {
                format!("Tienes {cuantos} pedidos programados para hoy")
            },
            detalle: Some("Ya salen en tu ruta de Mi día.".into()),
            enlace: Some("/app/mi-dia?filtro=programados".into()),
            clave: Some(format!("programados_hoy:{}:{}", momento.hoy, usuario.valor())),
        })
        .collect())
}

#[cfg(test)]
mod pruebas {
    use super::hace;

    #[test]
    fn dice_cuanto_hace_en_horas_y_minutos() {
        assert_eq!(hace(1), "hace 1 minuto");
        assert_eq!(hace(45), "hace 45 minutos");
        assert_eq!(hace(60), "hace 1 hora");
        assert_eq!(hace(125), "hace 2 horas y 5 minutos");
        assert_eq!(hace(61), "hace 1 hora y 1 minuto");
    }
}
