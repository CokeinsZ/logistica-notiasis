//! CAJ-02, CAJ-03, CAJ-05 y CAJ-06 · El reporte del periodo (fase 14): `GET /reporte` (la pantalla, que se imprime o se
//! guarda en PDF desde el navegador) y `GET /reporte/exportacion.xlsx` (lo mismo en Excel).

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp, TIPO_XLSX, descarga};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::desempeno::{MotivoContadoRespuesta, motivos};
use super::dinero::{DineroAhoraRespuesta, DineroDelPeriodoRespuesta};
use super::tablero::DiaDelTableroRespuesta;
use super::{ConteoPorGrupo, Estado, PeriodoPeticion, campo_invalido};
use crate::aplicacion::ErrorReportes;
use crate::aplicacion::reporte::{
    CancelacionesDelReporte, ConsultaDeReporte, DineroDelReporte, ReporteDelPeriodo,
};
use crate::dominio::caja::Caja;
use crate::dominio::proyeccion::{Esperados, Porcentaje, Porcentajes, Proyeccion};

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ReportePeticion {
    /// El primer día (AAAA-MM-DD).
    desde: Option<String>,
    /// El último día (AAAA-MM-DD).
    hasta: Option<String>,
    /// El % de los pendientes que se espera confirmar, de 0 a 100. Sin él, el real de cada moneda.
    confirmacion: Option<f64>,
    /// El % de los confirmados que se espera que se devuelvan, de 0 a 100. Sin él, el real de cada moneda.
    devolucion: Option<f64>,
}

impl ReportePeticion {
    fn consulta(self) -> Result<ConsultaDeReporte, ErrorReportes> {
        let porcentaje = |valor: Option<f64>, campo: &str| {
            valor
                .map(|v| {
                    Porcentaje::nuevo(v)
                        .ok_or_else(|| campo_invalido(campo, "Escribe un porcentaje de 0 a 100."))
                })
                .transpose()
        };
        let esperado = Porcentajes {
            confirmacion: porcentaje(self.confirmacion, "confirmacion")?,
            devolucion: porcentaje(self.devolucion, "devolucion")?,
        };
        let (desde, hasta) = PeriodoPeticion::de(self.desde, self.hasta).fechas()?;
        Ok(ConsultaDeReporte {
            desde,
            hasta,
            esperado,
        })
    }
}

/// El % de confirmación (de los pendientes) y el de devolución (de los confirmados), de 0 a 100. `null`: no hay de dónde
/// sacarlo.
#[derive(Serialize, ToSchema)]
pub(crate) struct PorcentajesDelReporteRespuesta {
    confirmacion: Option<f64>,
    devolucion: Option<f64>,
}

impl From<Porcentajes> for PorcentajesDelReporteRespuesta {
    fn from(p: Porcentajes) -> Self {
        Self {
            confirmacion: p.confirmacion.map(Porcentaje::valor),
            devolucion: p.devolucion.map(Porcentaje::valor),
        }
    }
}

/// Unos pedidos que se esperan, con su valor en la unidad menor.
#[derive(Serialize, ToSchema)]
pub(crate) struct EsperadosRespuesta {
    pedidos: i64,
    valor: i64,
}

impl From<Esperados> for EsperadosRespuesta {
    fn from(e: Esperados) -> Self {
        Self {
            pedidos: e.pedidos,
            valor: e.valor,
        }
    }
}

/// CAJ-02 · Lo que se espera de lo que todavía no termina: en curso + confirmaciones = entregas + devoluciones.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProyeccionRespuesta {
    confirmaciones: EsperadosRespuesta,
    entregas: EsperadosRespuesta,
    devoluciones: EsperadosRespuesta,
    /// La ganancia de las entregas.
    ganancia: i64,
    /// Los fletes de las devoluciones.
    fletes: i64,
    /// La ganancia menos los fletes.
    utilidad: i64,
    /// Los pedidos sin ganancia (les falta el costo): la utilidad no los cuenta.
    sin_ganancia: u32,
}

impl From<Proyeccion> for ProyeccionRespuesta {
    fn from(p: Proyeccion) -> Self {
        Self {
            utilidad: p.utilidad(),
            confirmaciones: p.confirmaciones.into(),
            entregas: p.entregas.into(),
            devoluciones: p.devoluciones.into(),
            ganancia: p.ganancia,
            fletes: p.fletes,
            sin_ganancia: p.sin_ganancia,
        }
    }
}

/// CAJ-03 · El resumen de caja, en la unidad menor.
#[derive(Serialize, ToSchema)]
pub(crate) struct CajaRespuesta {
    /// La ganancia de los entregados.
    ingreso: i64,
    /// Los fletes de los devueltos.
    devoluciones_cobradas: i64,
    /// Los costos que le tocan al periodo (CAJ-01).
    administrativos: i64,
    publicidad: i64,
    /// Ingreso − devoluciones cobradas − costos.
    utilidad_recibida: i64,
    /// Sobre los costos, en %. `null` sin costos.
    recibida_sobre_la_inversion: Option<f64>,
    /// La recibida más la utilidad de la proyección. `null` sin proyección.
    utilidad_proyectada: Option<i64>,
    proyectada_sobre_la_inversion: Option<f64>,
    /// Los entregados sin ganancia (les falta el costo): el ingreso no los cuenta.
    entregados_sin_ganancia: u32,
}

impl From<Caja> for CajaRespuesta {
    fn from(c: Caja) -> Self {
        let (recibida, proyectada) = (c.utilidad_recibida(), c.utilidad_proyectada());
        Self {
            ingreso: c.ingreso,
            devoluciones_cobradas: c.devoluciones_cobradas,
            administrativos: c.costos.administrativos,
            publicidad: c.costos.publicidad,
            utilidad_recibida: recibida,
            recibida_sobre_la_inversion: c.sobre_la_inversion(recibida),
            utilidad_proyectada: proyectada,
            proyectada_sobre_la_inversion: proyectada.and_then(|u| c.sobre_la_inversion(u)),
            entregados_sin_ganancia: c.entregados_sin_ganancia,
        }
    }
}

/// El dinero del periodo en una moneda.
#[derive(Serialize, ToSchema)]
pub(crate) struct DineroDelReporteRespuesta {
    #[schema(example = "COP")]
    moneda: String,
    pedidos: ConteoPorGrupo,
    /// DIN-04 · El valor de cada grupo y los promedios de los confirmados.
    periodo: DineroDelPeriodoRespuesta,
    /// DIN-05 · Lo pendiente y lo que sigue en curso, de los creados en el periodo.
    sin_terminar: DineroAhoraRespuesta,
    /// Los porcentajes que se cumplen hasta ahora: confirmados ÷ decididos y devueltos ÷ terminados.
    real: PorcentajesDelReporteRespuesta,
    /// Los que se usaron en la proyección.
    esperado: PorcentajesDelReporteRespuesta,
    /// `null` si falta uno de los dos porcentajes.
    proyeccion: Option<ProyeccionRespuesta>,
    caja: CajaRespuesta,
    /// Los meses del periodo (AAAA-MM) sin los costos de alguna tienda.
    meses_sin_costos: Vec<String>,
}

impl From<DineroDelReporte> for DineroDelReporteRespuesta {
    fn from(d: DineroDelReporte) -> Self {
        Self {
            // Los grupos vienen de la base ya revisados: sin uno desconocido.
            pedidos: d.pedidos.conteos().unwrap_or_default().into(),
            periodo: (&d.pedidos).into(),
            sin_terminar: (&d.pedidos).into(),
            real: d.real.into(),
            esperado: d.esperado.into(),
            proyeccion: d.proyeccion.map(Into::into),
            caja: d.caja.into(),
            meses_sin_costos: d.meses_sin_costos.iter().map(ToString::to_string).collect(),
            moneda: d.pedidos.moneda,
        }
    }
}

/// Los pedidos que el equipo canceló en el periodo (REP-07), por motivo.
#[derive(Serialize, ToSchema)]
pub(crate) struct CancelacionesDelReporteRespuesta {
    cancelados: u32,
    /// Los de más pedidos primero; «sin motivo» (`null`), al final.
    motivos: Vec<MotivoContadoRespuesta>,
}

impl From<CancelacionesDelReporte> for CancelacionesDelReporteRespuesta {
    fn from(c: CancelacionesDelReporte) -> Self {
        Self {
            cancelados: c.cancelados,
            motivos: motivos(c.motivos, c.valores.as_deref()),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ReporteRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// La tienda de trabajo. `null`: todas.
    tienda: Option<String>,
    total: ConteoPorGrupo,
    /// Los días con pedidos, del más viejo al más nuevo.
    dias: Vec<DiaDelTableroRespuesta>,
    /// Por moneda. `null` sin `ver_valores`.
    dinero: Option<Vec<DineroDelReporteRespuesta>>,
    /// `null` sin `ver_desempeno`.
    cancelaciones: Option<CancelacionesDelReporteRespuesta>,
}

impl From<ReporteDelPeriodo> for ReporteRespuesta {
    fn from(r: ReporteDelPeriodo) -> Self {
        Self {
            hoy: r.hoy.to_string(),
            desde: r.periodo.desde.to_string(),
            hasta: r.periodo.hasta.to_string(),
            tienda: r.tienda,
            total: r.total.into(),
            dias: r.dias.into_iter().map(Into::into).collect(),
            dinero: r.dinero.map(|d| d.into_iter().map(Into::into).collect()),
            cancelaciones: r.cancelaciones.map(Into::into),
        }
    }
}

/// El reporte del periodo (CAJ-05): los pedidos creados en él (también los borrados) y por día; con `ver_valores`, en
/// cada moneda, su valor, sus promedios, la proyección de lo que no ha terminado (CAJ-02) y la caja con los costos del
/// mes (CAJ-03); con `ver_desempeno`, los motivos de cancelación. Sin fechas, el de hoy; hasta dos años. Pide
/// `ver_pedidos`.
#[utoipa::path(get, path = "/reporte", tag = "reportes", params(ReportePeticion),
    responses((status = 200, description = "Correcto", body = ReporteRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha o un porcentaje inválidos, o un periodo de más de dos años (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn reporte(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<ReportePeticion>,
) -> Result<Json<ReporteRespuesta>, ErrorHttp> {
    Ok(Json(casos.reporte(&actor, p.consulta()?).await?.into()))
}

/// Descargar en Excel el reporte del periodo (CAJ-06), con lo mismo que la pantalla: «Resumen», «Pedidos por día» y, con
/// `ver_desempeno`, «Cancelaciones». Pide `ver_pedidos` y `exportar`.
#[utoipa::path(get, path = "/reporte/exportacion.xlsx", tag = "reportes", params(ReportePeticion),
    responses((status = 200, description = "El libro de Excel", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
              (status = 403, description = "Sin `ver_pedidos` o sin `exportar` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn excel_del_reporte(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<ReportePeticion>,
) -> Result<Response, ErrorHttp> {
    let archivo = casos.exportar_reporte(&actor, p.consulta()?).await?;
    Ok(descarga(&archivo.nombre, TIPO_XLSX, archivo.contenido))
}
