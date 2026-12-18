//! El dinero en las respuestas (fase 11): siempre por moneda y en la unidad menor de cada una. Solo sale con
//! `ver_valores`.

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp};
use serde::Serialize;
use utoipa::ToSchema;

use super::{Estado, PeriodoPeticion};
use crate::dominio::dinero::{PedidosDeMoneda, Sumas};
use crate::dominio::rentabilidad::RentabilidadDeProducto;

/// DIN-04 · El valor de cada grupo: la suma de los totales de sus pedidos, en la unidad menor.
#[derive(Serialize, ToSchema)]
pub(crate) struct ValorPorGrupoRespuesta {
    pendiente_confirmacion: i64,
    cancelado: i64,
    por_despachar: i64,
    en_camino: i64,
    en_oficina: i64,
    novedad: i64,
    entregado: i64,
    devolucion: i64,
    indemnizado_perdido: i64,
    sin_estado: i64,
    /// Todos.
    total: i64,
    /// Lo que avanzó: ni pendiente ni cancelado.
    confirmados: i64,
}

impl From<&PedidosDeMoneda> for ValorPorGrupoRespuesta {
    fn from(p: &PedidosDeMoneda) -> Self {
        let v = |grupo: &str| p.del_grupo(grupo).valor;
        Self {
            pendiente_confirmacion: v("pendiente_confirmacion"),
            cancelado: v("cancelado"),
            por_despachar: v("por_despachar"),
            en_camino: v("en_camino"),
            en_oficina: v("en_oficina"),
            novedad: v("novedad"),
            entregado: v("entregado"),
            devolucion: v("devolucion"),
            indemnizado_perdido: v("indemnizado_perdido"),
            sin_estado: v("sin_estado"),
            total: p.todos().valor,
            confirmados: p.confirmados().valor,
        }
    }
}

/// DIN-04 · El dinero de los pedidos creados en el periodo en una moneda.
#[derive(Serialize, ToSchema)]
pub(crate) struct DineroDelPeriodoRespuesta {
    #[schema(example = "COP")]
    moneda: String,
    valor: ValorPorGrupoRespuesta,
    /// De los confirmados, el total promedio. `null` sin confirmados.
    ticket_promedio: Option<i64>,
    /// De los confirmados con flete. `null` si ninguno lo tiene.
    flete_promedio: Option<i64>,
    /// El costo de los productos de un pedido, de los confirmados que lo tienen (a todas sus líneas les llegó el
    /// costo). `null` si ninguno.
    costo_promedio: Option<i64>,
    /// Lo que deja un pedido si se entrega (la ganancia exacta de Dropi o, mientras no llega, la estimada: total −
    /// costo − flete), de los confirmados que la tienen. `null` si ninguno.
    ganancia_promedio: Option<i64>,
    confirmados: u32,
    /// Los confirmados con ganancia (a los demás les falta el costo).
    con_ganancia: u32,
    /// De esos, los que tienen la exacta de Dropi; los demás van con la estimada.
    exactas: u32,
}

impl From<&PedidosDeMoneda> for DineroDelPeriodoRespuesta {
    fn from(p: &PedidosDeMoneda) -> Self {
        let c = p.confirmados();
        Self {
            moneda: p.moneda.clone(),
            valor: p.into(),
            ticket_promedio: c.ticket_promedio(),
            flete_promedio: c.flete_promedio(),
            costo_promedio: c.costo_promedio(),
            ganancia_promedio: c.ganancia_promedio(),
            confirmados: c.pedidos,
            con_ganancia: c.con_ganancia,
            exactas: c.exactas,
        }
    }
}

/// DIN-05 · El dinero de unos pedidos de «Ahora mismo».
#[derive(Serialize, ToSchema)]
pub(crate) struct DineroDeGrupoRespuesta {
    pedidos: u32,
    /// La suma de sus totales.
    valor: i64,
    /// La suma de sus fletes: lo que se pagaría si se devuelven. `null` si ninguno lo tiene.
    fletes: Option<i64>,
    /// Lo que dejarían si se entregan (la exacta o la estimada). `null` si ninguno la tiene.
    ganancia: Option<i64>,
    /// Los que tienen ganancia (a los demás les falta el costo).
    con_ganancia: u32,
    /// De esos, los que tienen la exacta de Dropi.
    exactas: u32,
}

impl From<Sumas> for DineroDeGrupoRespuesta {
    fn from(s: Sumas) -> Self {
        Self {
            pedidos: s.pedidos,
            valor: s.valor,
            fletes: s.fletes(),
            ganancia: s.ganancia(),
            con_ganancia: s.con_ganancia,
            exactas: s.exactas,
        }
    }
}

/// DIN-05 · El dinero de «Ahora mismo» en una moneda.
#[derive(Serialize, ToSchema)]
pub(crate) struct DineroAhoraRespuesta {
    #[schema(example = "COP")]
    moneda: String,
    /// Los pendientes de confirmar.
    pendientes: DineroDeGrupoRespuesta,
    /// Los que siguen en curso: por despachar, en camino, en oficina o en novedad.
    en_curso: DineroDeGrupoRespuesta,
}

impl From<&PedidosDeMoneda> for DineroAhoraRespuesta {
    fn from(p: &PedidosDeMoneda) -> Self {
        Self {
            moneda: p.moneda.clone(),
            pendientes: p.del_grupo("pendiente_confirmacion").into(),
            en_curso: p.en_curso().into(),
        }
    }
}

/// DIN-07 · Lo que dejó un producto en una moneda.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoRentableRespuesta {
    /// El producto en el origen; `null` si no lo trae.
    producto_id_externo: Option<i64>,
    #[schema(example = "CREMA FACIAL")]
    nombre: String,
    #[schema(example = "COP")]
    moneda: String,
    /// Los pedidos creados en el periodo que lo llevaban.
    pedidos: u32,
    confirmados: u32,
    entregados: u32,
    devueltos: u32,
    /// Por despachar, en camino, en oficina o en novedad.
    en_curso: u32,
    /// El valor de los entregados (su parte, si el pedido llevaba otros productos).
    ventas: i64,
    /// El costo de los entregados que lo tienen. `null` si ninguno.
    costo: Option<i64>,
    /// Los fletes de los entregados.
    fletes: i64,
    /// Los fletes de los devueltos: los cobra Dropi.
    devoluciones_cobradas: i64,
    /// La ganancia de los entregados (exacta o estimada) menos las devoluciones cobradas. `null` si no hay entregados
    /// con ganancia ni devueltos.
    ganancia_neta: Option<i64>,
    /// Entregados sin ganancia (les falta el costo): la ganancia neta no los cuenta.
    entregados_sin_ganancia: u32,
    /// Entregados con la ganancia exacta de Dropi.
    exactas: u32,
}

impl From<RentabilidadDeProducto> for ProductoRentableRespuesta {
    fn from(p: RentabilidadDeProducto) -> Self {
        Self {
            producto_id_externo: p.id_externo,
            nombre: p.nombre,
            moneda: p.moneda,
            pedidos: p.pedidos,
            confirmados: p.confirmados,
            entregados: p.entregados,
            devueltos: p.devueltos,
            en_curso: p.en_curso,
            ventas: p.ventas,
            costo: p.costo,
            fletes: p.fletes,
            devoluciones_cobradas: p.devoluciones_cobradas,
            ganancia_neta: p.ganancia_neta,
            entregados_sin_ganancia: p.entregados_sin_ganancia,
            exactas: p.exactas,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RentabilidadRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Los de más pedidos primero, hasta 100; cada moneda aparte.
    productos: Vec<ProductoRentableRespuesta>,
    /// Los productos que no caben en la lista.
    otros_productos: u32,
}

/// La rentabilidad por producto (DIN-07): de los pedidos creados en el periodo que llevaban cada producto, cuántos se
/// confirmaron, entregaron y devolvieron, sus ventas, su costo, sus fletes, las devoluciones cobradas y la ganancia
/// neta, en cada moneda. Un pedido con varios productos reparte su dinero entre ellos según su costo. Sin fechas, los
/// de hoy; hasta dos años. Pide `ver_pedidos` y `ver_valores`.
#[utoipa::path(get, path = "/tablero/rentabilidad", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = RentabilidadRespuesta),
              (status = 403, description = "Sin `ver_pedidos` o sin `ver_valores` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, al revés o un periodo de más de dos años (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn rentabilidad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<RentabilidadRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let r = casos.rentabilidad(&actor, desde, hasta).await?;
    Ok(Json(RentabilidadRespuesta {
        hoy: r.hoy.to_string(),
        desde: r.periodo.desde.to_string(),
        hasta: r.periodo.hasta.to_string(),
        productos: r.rentabilidad.productos.into_iter().map(Into::into).collect(),
        otros_productos: r.rentabilidad.otros_productos,
    }))
}
