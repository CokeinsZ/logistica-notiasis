//! El tablero de pedidos (REP-01 a REP-04, CLI-03).

use axum::Json;
use axum::extract::State;
use jiff::civil::Date;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp};
use serde::Serialize;
use utoipa::ToSchema;

use super::dinero::{DineroAhoraRespuesta, DineroDelPeriodoRespuesta};
use super::{ConteoPorGrupo, Estado, PeriodoPeticion, ValorPorMonedaRespuesta};
use crate::dominio::PorGrupo;

#[derive(Serialize, ToSchema)]
pub(crate) struct TableroAhoraRespuesta {
    /// El día de la empresa.
    hoy: String,
    grupos: ConteoPorGrupo,
    /// DIN-05 · El dinero de los pendientes y de lo que sigue en curso, por moneda. `null` sin `ver_valores`.
    dinero: Option<Vec<DineroAhoraRespuesta>>,
}

/// «Ahora mismo» (REP-01): cuántos pedidos hay en cada grupo, de los creados entre `desde` y `hasta` (sin fechas,
/// de todos). Con `ver_valores`, también su dinero (DIN-05): el valor de los pendientes y lo que dejarían, y el de lo
/// que sigue en curso, sus fletes y su ganancia. Pide `ver_pedidos`.
#[utoipa::path(get, path = "/tablero/ahora", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = TableroAhoraRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, o la inicial después de la final (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn tablero_ahora(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<TableroAhoraRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let t = casos.tablero_ahora(&actor, desde, hasta).await?;
    Ok(Json(TableroAhoraRespuesta {
        hoy: t.hoy.to_string(),
        grupos: t.grupos.into(),
        dinero: t.dinero.map(|monedas| monedas.iter().map(Into::into).collect()),
    }))
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DiaDelTableroRespuesta {
    /// El día de creación (AAAA-MM-DD).
    fecha: String,
    grupos: ConteoPorGrupo,
}

impl From<(Date, PorGrupo)> for DiaDelTableroRespuesta {
    fn from((fecha, grupos): (Date, PorGrupo)) -> Self {
        Self {
            fecha: fecha.to_string(),
            grupos: grupos.into(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct TransportadoraDelTableroRespuesta {
    /// Como la escribe el origen; «Sin transportadora» si no tiene.
    nombre: String,
    grupos: ConteoPorGrupo,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct CiudadDelTableroRespuesta {
    /// Como la escribe el origen.
    ciudad: String,
    departamento: String,
    /// El municipio reconocido, si se reconoció (para la transportadora recomendada).
    municipio_id: Option<i32>,
    grupos: ConteoPorGrupo,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct EstadoDelTableroRespuesta {
    /// El estado en el origen.
    estado: String,
    /// Su grupo.
    grupo: String,
    pedidos: u32,
}

/// Un pedido de un cliente con más de uno en el periodo (sin datos personales).
#[derive(Serialize, ToSchema)]
pub(crate) struct PedidoDuplicadoRespuesta {
    id: i64,
    /// El número en el origen.
    id_externo: i64,
    /// RFC 3339.
    creado_en: String,
    /// El día y la hora de la creación en la zona de la empresa.
    #[schema(example = "2026-12-05 09:41")]
    fecha_hora: String,
    /// El estado en el origen.
    estado: String,
    grupo: String,
    /// Hasta 80 letras.
    productos: String,
}

/// Un cliente con más de un pedido: la ciudad de su primer pedido y sus pedidos, del más viejo al más nuevo.
#[derive(Serialize, ToSchema)]
pub(crate) struct ClienteDuplicadoRespuesta {
    ciudad: String,
    departamento: String,
    pedidos: Vec<PedidoDuplicadoRespuesta>,
}

/// CLI-03 · Los clientes (reconocidos por su celular) con más de un pedido en el periodo.
#[derive(Serialize, ToSchema)]
pub(crate) struct DuplicadosRespuesta {
    /// Los pedidos de más: la suma de (pedidos del cliente − 1).
    pedidos: u32,
    clientes: u32,
    /// Pedidos sin un celular reconocible (no se pueden comparar).
    sin_telefono: u32,
    /// Los de primer pedido más reciente primero, hasta 150.
    lista: Vec<ClienteDuplicadoRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct TableroPeriodoRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Los pedidos creados en el periodo, por grupo.
    total: ConteoPorGrupo,
    /// La suma de los entregados, por moneda (nunca se suman monedas distintas). `null` sin `ver_valores`.
    valor_entregado: Option<Vec<ValorPorMonedaRespuesta>>,
    /// DIN-04 · El valor de cada grupo y los promedios del periodo (ticket, flete, costo y ganancia), por moneda.
    /// `null` sin `ver_valores`.
    dinero: Option<Vec<DineroDelPeriodoRespuesta>>,
    /// Solo los días con pedidos, del más viejo al más nuevo.
    dias: Vec<DiaDelTableroRespuesta>,
    /// De más a menos pedidos.
    transportadoras: Vec<TransportadoraDelTableroRespuesta>,
    /// Las 60 de más pedidos.
    ciudades: Vec<CiudadDelTableroRespuesta>,
    /// De más a menos pedidos.
    estados: Vec<EstadoDelTableroRespuesta>,
    duplicados: DuplicadosRespuesta,
}

/// Los pedidos creados en el periodo (REP-02 a REP-04, CLI-03): por grupo, por día, por transportadora, por ciudad
/// y por estado, y los clientes con más de un pedido. Sin fechas, los de hoy; hasta dos años. El valor entregado y el
/// dinero del periodo (DIN-04: el valor de cada grupo y los promedios) salen solo con `ver_valores`. Pide
/// `ver_pedidos`.
#[utoipa::path(get, path = "/tablero/periodo", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = TableroPeriodoRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, al revés o un periodo de más de dos años (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn tablero_del_periodo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<TableroPeriodoRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let t = casos.tablero_del_periodo(&actor, desde, hasta).await?;
    let zona = t.zona;
    let a = t.agregados;
    let d = t.duplicados;
    Ok(Json(TableroPeriodoRespuesta {
        hoy: t.hoy.to_string(),
        desde: t.periodo.desde.to_string(),
        hasta: t.periodo.hasta.to_string(),
        total: a.total.into(),
        valor_entregado: t.valores.then(|| {
            a.valor_entregado
                .into_iter()
                .map(|v| ValorPorMonedaRespuesta {
                    moneda: v.moneda,
                    total: v.total,
                })
                .collect()
        }),
        dinero: t.dinero.map(|monedas| monedas.iter().map(Into::into).collect()),
        dias: a.dias.into_iter().map(Into::into).collect(),
        transportadoras: a
            .transportadoras
            .into_iter()
            .map(|(nombre, grupos)| TransportadoraDelTableroRespuesta {
                nombre,
                grupos: grupos.into(),
            })
            .collect(),
        ciudades: a
            .ciudades
            .into_iter()
            .map(|c| CiudadDelTableroRespuesta {
                ciudad: c.ciudad,
                departamento: c.departamento,
                municipio_id: c.municipio_id,
                grupos: c.grupos.into(),
            })
            .collect(),
        estados: a
            .estados
            .into_iter()
            .map(|e| EstadoDelTableroRespuesta {
                estado: e.estado,
                grupo: e.grupo,
                pedidos: e.pedidos,
            })
            .collect(),
        duplicados: DuplicadosRespuesta {
            pedidos: d.pedidos,
            clientes: d.clientes,
            sin_telefono: d.sin_telefono,
            lista: d
                .lista
                .into_iter()
                .map(|cliente| ClienteDuplicadoRespuesta {
                    ciudad: cliente.ciudad,
                    departamento: cliente.departamento,
                    pedidos: cliente
                        .pedidos
                        .into_iter()
                        .map(|p| PedidoDuplicadoRespuesta {
                            id: p.id,
                            id_externo: p.id_externo,
                            creado_en: p.creado_en.to_string(),
                            fecha_hora: zona
                                .to_datetime(p.creado_en)
                                .strftime("%Y-%m-%d %H:%M")
                                .to_string(),
                            estado: p.estado,
                            grupo: p.grupo,
                            productos: p.productos,
                        })
                        .collect(),
                })
                .collect(),
        },
    }))
}

/// ENV-10 · Cómo le fue a una transportadora en una ciudad.
#[derive(Serialize, ToSchema)]
pub(crate) struct RendimientoRespuesta {
    /// Como la escribe el origen; «Sin transportadora» si no tiene.
    nombre: String,
    /// Los que ya recogió: en camino, en oficina, en novedad, entregados, devueltos o perdidos.
    despachados: u32,
    /// En camino, en oficina o en novedad.
    en_curso: u32,
    entregados: u32,
    devueltos: u32,
    /// Indemnizados o perdidos.
    perdidos: u32,
    /// Entregados, devueltos y perdidos.
    terminados: u32,
    /// Entregados ÷ terminados (de 0 a 1); `null` si ninguno terminó.
    #[schema(example = 0.92)]
    efectividad: Option<f64>,
    /// La mediana de los días desde que salió hasta que se entregó (de los pedidos que se guardan); `null` sin
    /// entregas medidas.
    #[schema(example = 2.5)]
    dias_hasta_entregar: Option<f64>,
    /// De cuántas entregas salen los días.
    entregas_medidas: u32,
}

/// ENV-10 · Una ciudad (como la escribe el origen) con sus transportadoras.
#[derive(Serialize, ToSchema)]
pub(crate) struct CiudadConTransportadorasRespuesta {
    ciudad: String,
    departamento: String,
    /// El municipio reconocido, si se reconoció (para la transportadora recomendada).
    municipio_id: Option<i32>,
    despachados: u32,
    /// De más a menos despachos.
    transportadoras: Vec<RendimientoRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct TransportadorasPorCiudadRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Las 60 de más despachos.
    ciudades: Vec<CiudadConTransportadorasRespuesta>,
}

/// Cómo le fue a cada transportadora en cada ciudad con los pedidos creados en el periodo (ENV-10): despachados,
/// entregados, devueltos, la efectividad (entregados de los que terminaron) y los días hasta entregar. Sin fechas,
/// los de hoy; hasta dos años. Pide `ver_pedidos`.
#[utoipa::path(get, path = "/tablero/transportadoras-por-ciudad", tag = "reportes", params(PeriodoPeticion),
    responses((status = 200, description = "Correcto", body = TransportadorasPorCiudadRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, al revés o un periodo de más de dos años (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn transportadoras_por_ciudad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(periodo): Consulta<PeriodoPeticion>,
) -> Result<Json<TransportadorasPorCiudadRespuesta>, ErrorHttp> {
    let (desde, hasta) = periodo.fechas()?;
    let r = casos.rendimiento_de_transportadoras(&actor, desde, hasta).await?;
    Ok(Json(TransportadorasPorCiudadRespuesta {
        hoy: r.hoy.to_string(),
        desde: r.periodo.desde.to_string(),
        hasta: r.periodo.hasta.to_string(),
        ciudades: r
            .ciudades
            .into_iter()
            .map(|c| CiudadConTransportadorasRespuesta {
                ciudad: c.ciudad,
                departamento: c.departamento,
                municipio_id: c.municipio_id,
                despachados: c.despachados,
                transportadoras: c
                    .transportadoras
                    .into_iter()
                    .map(|t| RendimientoRespuesta {
                        terminados: t.terminados(),
                        nombre: t.transportadora,
                        despachados: t.despachados,
                        en_curso: t.en_curso,
                        entregados: t.entregados,
                        devueltos: t.devueltos,
                        perdidos: t.perdidos,
                        efectividad: t.efectividad,
                        dias_hasta_entregar: t.dias_hasta_entregar,
                        entregas_medidas: t.entregas_medidas,
                    })
                    .collect(),
            })
            .collect(),
    }))
}
