//! El desempeño del equipo (REP-05), los motivos de cancelación (REP-07) y la efectividad real (REP-06).

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp};
use serde::Serialize;
use utoipa::ToSchema;

use super::{Estado, PeriodoPeticion, ValorPorMonedaRespuesta};
use crate::dominio::cancelaciones::{MotivoContado, ValorDeMotivo};
use crate::dominio::efectividad::Efectividad;
use crate::dominio::{Cifras, CifrasDelDia};

/// Cuántos pedidos (uno por pedido: confirmado gana a cancelado y este a gestionado).
#[derive(Serialize, ToSchema)]
pub(crate) struct CifrasRespuesta {
    gestionados: u32,
    confirmados: u32,
    cancelados: u32,
    total: u32,
}

impl From<Cifras> for CifrasRespuesta {
    fn from(c: Cifras) -> Self {
        Self {
            gestionados: c.gestionados,
            confirmados: c.confirmados,
            cancelados: c.cancelados,
            total: c.total(),
        }
    }
}

/// Las cifras de un día, en total y por franja.
#[derive(Serialize, ToSchema)]
pub(crate) struct CifrasDelDiaRespuesta {
    gestionados: u32,
    confirmados: u32,
    cancelados: u32,
    total: u32,
    /// Antes de las 12:00, de 12:00 a 18:00 y desde las 18:00 (la hora del resultado que ganó).
    franjas: Vec<CifrasRespuesta>,
}

impl From<CifrasDelDia> for CifrasDelDiaRespuesta {
    fn from(d: CifrasDelDia) -> Self {
        Self {
            gestionados: d.total.gestionados,
            confirmados: d.total.confirmados,
            cancelados: d.total.cancelados,
            total: d.total.total(),
            franjas: d.franjas.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PersonaDelDesempenoRespuesta {
    id: i64,
    /// Vacío si ya no se conoce.
    nombre: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct HoyDePersonaRespuesta {
    usuario_id: i64,
    hoy: CifrasDelDiaRespuesta,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DesempenoHoyRespuesta {
    /// El día de la empresa.
    hoy: String,
    /// La hora de la empresa.
    #[schema(example = "15:42")]
    hora: String,
    /// Quienes confirman y quienes tienen resultados hoy, por nombre.
    personas: Vec<PersonaDelDesempenoRespuesta>,
    /// Un pedido trabajado por dos personas cuenta una vez.
    equipo: CifrasDelDiaRespuesta,
    /// Una por cada una de `personas`, en el mismo orden.
    por_persona: Vec<HoyDePersonaRespuesta>,
}

/// Lo de hoy (REP-05), del equipo y de cada persona, en total y por franja. Pide `ver_desempeno`.
#[utoipa::path(get, path = "/desempeno/hoy", tag = "reportes",
    responses((status = 200, description = "Correcto", body = DesempenoHoyRespuesta),
              (status = 403, description = "Sin `ver_desempeno` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn desempeno_de_hoy(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<DesempenoHoyRespuesta>, ErrorHttp> {
    let d = casos.desempeno_de_hoy(&actor).await?;
    Ok(Json(DesempenoHoyRespuesta {
        hoy: d.hoy.to_string(),
        hora: d.hora.strftime("%H:%M").to_string(),
        por_persona: d
            .personas
            .iter()
            .zip(d.por_persona)
            .map(|((u, _), c)| HoyDePersonaRespuesta {
                usuario_id: u.valor(),
                hoy: c.into(),
            })
            .collect(),
        personas: d
            .personas
            .into_iter()
            .map(|(u, nombre)| PersonaDelDesempenoRespuesta {
                id: u.valor(),
                nombre,
            })
            .collect(),
        equipo: d.equipo.into(),
    }))
}

#[derive(Serialize, ToSchema)]
pub(crate) struct CifrasDePersonaRespuesta {
    usuario_id: i64,
    gestionados: u32,
    confirmados: u32,
    cancelados: u32,
    total: u32,
}

/// Las salidas de pendiente que nadie marcó.
#[derive(Serialize, ToSchema)]
pub(crate) struct SinMarcarRespuesta {
    confirmados: u32,
    cancelados: u32,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DiaDeDesempenoRespuesta {
    fecha: String,
    equipo: CifrasRespuesta,
    /// Solo las personas con algo ese día, en el orden de `personas`.
    por_persona: Vec<CifrasDePersonaRespuesta>,
    sin_marcar: SinMarcarRespuesta,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DesempenoRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Quienes confirman y quienes tienen resultados en el periodo, por nombre.
    personas: Vec<PersonaDelDesempenoRespuesta>,
    /// Todos los días del periodo, del más nuevo al más viejo.
    dias: Vec<DiaDeDesempenoRespuesta>,
}

/// El desempeño día por día (REP-05), del equipo y de cada persona, con los «sin marcar». Por omisión, los
/// últimos 7 días; si empieza más de 120 días antes de `hasta`, empieza 120 días antes. Pide `ver_desempeno`.
#[utoipa::path(get, path = "/desempeno", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = DesempenoRespuesta),
              (status = 403, description = "Sin `ver_desempeno` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, o la inicial después de la final (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn desempeno_por_dia(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<DesempenoRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let d = casos.desempeno_por_dia(&actor, desde, hasta).await?;
    Ok(Json(DesempenoRespuesta {
        hoy: d.hoy.to_string(),
        desde: d.periodo.desde.to_string(),
        hasta: d.periodo.hasta.to_string(),
        personas: d
            .personas
            .into_iter()
            .map(|(u, nombre)| PersonaDelDesempenoRespuesta {
                id: u.valor(),
                nombre,
            })
            .collect(),
        dias: d
            .dias
            .into_iter()
            .map(|dia| DiaDeDesempenoRespuesta {
                fecha: dia.fecha.to_string(),
                equipo: dia.equipo.into(),
                por_persona: dia
                    .por_persona
                    .into_iter()
                    .map(|(u, c)| CifrasDePersonaRespuesta {
                        usuario_id: u.valor(),
                        gestionados: c.gestionados,
                        confirmados: c.confirmados,
                        cancelados: c.cancelados,
                        total: c.total(),
                    })
                    .collect(),
                sin_marcar: SinMarcarRespuesta {
                    confirmados: dia.sin_marcar.confirmados,
                    cancelados: dia.sin_marcar.cancelados,
                },
            })
            .collect(),
    }))
}

/// Cuántos pedidos cancelados con un motivo.
#[derive(Serialize, ToSchema)]
pub(crate) struct MotivoContadoRespuesta {
    /// `null`: sin motivo (se canceló sin elegir uno: antes de tener motivos o sin motivos activos).
    #[schema(example = "Ya no lo quiere")]
    motivo: Option<String>,
    pedidos: u32,
    /// DIN-06 · El valor de esos cancelados por moneda, sin los retirados. `null` sin `ver_valores` y en los motivos
    /// de cada producto.
    valores: Option<Vec<ValorPorMonedaRespuesta>>,
}

/// Los motivos, con su valor si se pidió (`valores`: el de cada motivo y moneda).
pub(super) fn motivos(
    lista: Vec<MotivoContado>,
    valores: Option<&[ValorDeMotivo]>,
) -> Vec<MotivoContadoRespuesta> {
    lista
        .into_iter()
        .map(|m| MotivoContadoRespuesta {
            valores: valores.map(|v| {
                v.iter()
                    .filter(|x| x.motivo == m.motivo)
                    .map(|x| ValorPorMonedaRespuesta {
                        moneda: x.moneda.clone(),
                        total: x.valor,
                    })
                    .collect()
            }),
            motivo: m.motivo,
            pedidos: m.pedidos,
        })
        .collect()
}

/// DIN-06 · El valor de todos los cancelados, por moneda.
fn valor_total(valores: &[ValorDeMotivo]) -> Vec<ValorPorMonedaRespuesta> {
    let mut por_moneda: std::collections::BTreeMap<&str, i64> = std::collections::BTreeMap::new();
    for v in valores {
        *por_moneda.entry(v.moneda.as_str()).or_default() += v.valor;
    }
    por_moneda
        .into_iter()
        .map(|(moneda, total)| ValorPorMonedaRespuesta {
            moneda: moneda.to_owned(),
            total,
        })
        .collect()
}

/// Los pedidos cancelados que llevaban un producto.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoCanceladoRespuesta {
    /// El producto en el origen; `null` si no lo trae.
    producto_id_externo: Option<i64>,
    #[schema(example = "CREMA FACIAL")]
    nombre: String,
    pedidos: u32,
    /// Los de más pedidos primero; «sin motivo» (`null`), al final.
    motivos: Vec<MotivoContadoRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct MotivosDeCancelacionRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Los pedidos que el equipo canceló (los cancelados del equipo en el desempeño).
    cancelados: u32,
    /// DIN-06 · El valor de todos ellos por moneda, sin los retirados. `null` sin `ver_valores`.
    valor_total: Option<Vec<ValorPorMonedaRespuesta>>,
    /// Los de más pedidos primero; «sin motivo» (`null`), al final.
    motivos: Vec<MotivoContadoRespuesta>,
    /// Los de más cancelados primero, hasta 200. Un pedido con dos productos cuenta en los dos.
    productos: Vec<ProductoCanceladoRespuesta>,
    /// Los productos con cancelados que no caben en la lista.
    otros_productos: u32,
}

/// Los motivos de cancelación (REP-07): los pedidos que el equipo canceló en el periodo (uno por pedido y día, como
/// en el desempeño), por motivo y por producto; con `ver_valores`, también su valor (DIN-06). El periodo es el del
/// desempeño por día: por omisión, los últimos 7 días; si empieza más de 120 días antes de `hasta`, empieza 120 días
/// antes. Pide `ver_desempeno`.
#[utoipa::path(get, path = "/desempeno/motivos", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = MotivosDeCancelacionRespuesta),
              (status = 403, description = "Sin `ver_desempeno` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, o la inicial después de la final (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn motivos_de_cancelacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<MotivosDeCancelacionRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let m = casos.motivos_de_cancelacion(&actor, desde, hasta).await?;
    Ok(Json(MotivosDeCancelacionRespuesta {
        hoy: m.hoy.to_string(),
        desde: m.periodo.desde.to_string(),
        hasta: m.periodo.hasta.to_string(),
        cancelados: m.resumen.cancelados,
        valor_total: m.valores.as_deref().map(valor_total),
        motivos: motivos(m.resumen.motivos, m.valores.as_deref()),
        productos: m
            .resumen
            .productos
            .into_iter()
            .map(|p| ProductoCanceladoRespuesta {
                producto_id_externo: p.id_externo,
                nombre: p.nombre,
                pedidos: p.pedidos,
                motivos: motivos(p.motivos, None),
            })
            .collect(),
        otros_productos: m.resumen.otros_productos,
    }))
}

/// Cómo van hoy unos pedidos confirmados.
#[derive(Serialize, ToSchema)]
pub(crate) struct CifrasDeEfectividadRespuesta {
    confirmados: u32,
    entregados: u32,
    devueltos: u32,
    /// Indemnizados o perdidos.
    perdidos: u32,
    /// Cancelados después de confirmarlos.
    cancelados: u32,
    /// Por despachar, en camino, en oficina, en novedad, de nuevo pendientes o sin un estado conocido.
    en_curso: u32,
    /// Entregados, devueltos, perdidos y cancelados.
    terminados: u32,
    /// Entregados ÷ terminados (de 0 a 1); `null` si ninguno terminó.
    #[schema(example = 0.75)]
    efectividad: Option<f64>,
}

impl From<Efectividad> for CifrasDeEfectividadRespuesta {
    fn from(e: Efectividad) -> Self {
        Self {
            confirmados: e.confirmados,
            entregados: e.entregados,
            devueltos: e.devueltos,
            perdidos: e.perdidos,
            cancelados: e.cancelados,
            en_curso: e.en_curso,
            terminados: e.terminados(),
            efectividad: e.real(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct EfectividadDePersonaRespuesta {
    usuario_id: i64,
    /// Vacío si ya no se conoce.
    nombre: String,
    cifras: CifrasDeEfectividadRespuesta,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct EfectividadRealRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Las personas con pedidos confirmados en el periodo, por nombre.
    personas: Vec<EfectividadDePersonaRespuesta>,
    /// Las salidas confirmadas que nadie marcó.
    sin_marcar: CifrasDeEfectividadRespuesta,
    /// Las personas y lo sin marcar: cada pedido cuenta una vez.
    equipo: CifrasDeEfectividadRespuesta,
}

/// La efectividad real (REP-06): de los pedidos que salieron de pendiente como confirmados en el periodo, cómo van
/// hoy, por quien los marcó (la atribución de las salidas; cada pedido cuenta una vez, en su última salida
/// confirmada). La efectividad es la parte entregada de los que terminaron (entregados, devueltos, perdidos o
/// cancelados después). El periodo es el del desempeño por día: por omisión, los últimos 7 días; si empieza más de
/// 120 días antes de `hasta`, empieza 120 días antes. Pide `ver_desempeno`.
#[utoipa::path(get, path = "/desempeno/efectividad", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = EfectividadRealRespuesta),
              (status = 403, description = "Sin `ver_desempeno` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, o la inicial después de la final (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn efectividad_real(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<EfectividadRealRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let e = casos.efectividad_real(&actor, desde, hasta).await?;
    Ok(Json(EfectividadRealRespuesta {
        hoy: e.hoy.to_string(),
        desde: e.periodo.desde.to_string(),
        hasta: e.periodo.hasta.to_string(),
        personas: e
            .personas
            .into_iter()
            .map(|(u, nombre, cifras)| EfectividadDePersonaRespuesta {
                usuario_id: u.valor(),
                nombre,
                cifras: cifras.into(),
            })
            .collect(),
        sin_marcar: e.sin_marcar.into(),
        equipo: e.equipo.into(),
    }))
}
