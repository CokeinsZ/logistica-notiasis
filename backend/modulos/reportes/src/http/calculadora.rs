//! La calculadora (CAL-05): las cifras reales con las que se llena.

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp};
use serde::Serialize;
use utoipa::ToSchema;

use super::{ConteoPorGrupo, Estado, PeriodoPeticion};
use crate::dominio::calculadora::CifrasReales;

/// Las cifras reales de los pedidos creados en el periodo en una moneda.
#[derive(Serialize, ToSchema)]
pub(crate) struct CifrasDeMonedaRespuesta {
    #[schema(example = "COP")]
    moneda: String,
    /// Los pedidos creados en el periodo en esta moneda, por grupo (los mismos del tablero).
    grupos: ConteoPorGrupo,
    /// Confirmados y cancelados: la base del % de confirmación.
    decididos: u32,
    /// Entregados, devueltos y perdidos: la base del % de entrega.
    terminados: u32,
    /// Confirmados ÷ decididos, en %, con un decimal. `null` sin decididos.
    #[schema(example = 72.5)]
    porcentaje_confirmacion: Option<f64>,
    /// Entregados ÷ terminados, en %, con un decimal. `null` sin terminados.
    #[schema(example = 81.3)]
    porcentaje_entrega: Option<f64>,
    /// El total promedio de los confirmados, en la unidad menor. `null` sin confirmados o sin `ver_valores`.
    precio_promedio: Option<i64>,
    /// El flete promedio de los confirmados, en la unidad menor. `null` sin confirmados o sin `ver_valores`.
    flete_promedio: Option<i64>,
    /// El costo de los productos de un pedido, de los confirmados que lo tienen, en la unidad menor (fase 11). `null`
    /// si ninguno lo tiene o sin `ver_valores`.
    costo_promedio: Option<i64>,
}

impl From<CifrasReales> for CifrasDeMonedaRespuesta {
    fn from(c: CifrasReales) -> Self {
        Self {
            decididos: c.decididos(),
            terminados: c.terminados(),
            moneda: c.moneda,
            grupos: c.grupos.into(),
            porcentaje_confirmacion: c.confirmacion,
            porcentaje_entrega: c.entrega,
            precio_promedio: c.precio_promedio,
            flete_promedio: c.flete_promedio,
            costo_promedio: c.costo_promedio,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct CifrasDeLaCalculadoraRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Una por moneda (nunca se suman monedas distintas), por su código; vacía si no hay pedidos.
    monedas: Vec<CifrasDeMonedaRespuesta>,
    /// Quien pregunta ve los valores (`ver_valores`): el precio y el flete promedio.
    valores: bool,
}

/// Las cifras reales para llenar la calculadora (CAL-05): de los pedidos creados en el periodo, en cada moneda, el %
/// de confirmación (de los decididos), el % de entrega (de los terminados) y, con `ver_valores`, el precio, el flete y
/// el costo promedio de los confirmados. Sin fechas, los de hoy; hasta dos años. Pide `ver_pedidos`.
#[utoipa::path(get, path = "/calculadora/cifras", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = CifrasDeLaCalculadoraRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, al revés o un periodo de más de dos años (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn cifras_de_la_calculadora(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<CifrasDeLaCalculadoraRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let c = casos.cifras_de_la_calculadora(&actor, desde, hasta).await?;
    Ok(Json(CifrasDeLaCalculadoraRespuesta {
        hoy: c.hoy.to_string(),
        desde: c.periodo.desde.to_string(),
        hasta: c.periodo.hasta.to_string(),
        monedas: c.monedas.into_iter().map(Into::into).collect(),
        valores: c.valores,
    }))
}
