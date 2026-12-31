//! La logística (LOG-01 a LOG-10, fase 13): `POST /logistica` (un nivel del árbol), `GET /logistica/opciones` (lo que
//! se puede elegir en los filtros), `GET /logistica/producto` (el detalle de un producto) y
//! `POST /logistica/exportacion.xlsx` (el Excel). Los filtros van en el cuerpo (listas de nombres que pueden traer
//! comas), por eso un nivel y el Excel se piden con `POST`.

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use plataforma::http::{ConEmpresa, Consulta, CuerpoJson, ErrorHttp, TIPO_XLSX, descarga};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{Estado, PeriodoPeticion, campo_invalido, mes};
use crate::aplicacion::ErrorReportes;
use crate::aplicacion::logistica::{
    ConsultaDeLogistica, DetalleDeProducto, NivelDeLogistica, TiendaIncompleta,
};
use crate::dominio::logistica::{Cifra, Columna, Dimension, Fila, Filtros, Medidas, Opciones, Rango, Valor};

/// Una dimensión del árbol: la vista empieza por ella.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DimensionDeLogistica {
    Producto,
    Transportadora,
    Departamento,
    Ciudad,
}

impl From<DimensionDeLogistica> for Dimension {
    fn from(d: DimensionDeLogistica) -> Self {
        match d {
            DimensionDeLogistica::Producto => Self::Producto,
            DimensionDeLogistica::Transportadora => Self::Transportadora,
            DimensionDeLogistica::Departamento => Self::Departamento,
            DimensionDeLogistica::Ciudad => Self::Ciudad,
        }
    }
}

impl From<Dimension> for DimensionDeLogistica {
    fn from(d: Dimension) -> Self {
        match d {
            Dimension::Producto => Self::Producto,
            Dimension::Transportadora => Self::Transportadora,
            Dimension::Departamento => Self::Departamento,
            Dimension::Ciudad => Self::Ciudad,
        }
    }
}

/// La cifra por la que se filtran las filas del primer nivel (LOG-10).
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CifraDeLogistica {
    /// Entregados ÷ terminados, en %.
    Efectividad,
    /// Devueltos ÷ confirmados, en %.
    Devolucion,
    Confirmados,
    /// En la unidad menor de la moneda.
    FletePromedio,
    /// En la unidad menor de la moneda.
    GananciaNeta,
}

/// Una columna de la tabla (LOG-09, LOG-11).
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ColumnaDeLogistica {
    Confirmados,
    PorcentajeDelTotal,
    EnCurso,
    Entregados,
    Devueltos,
    Perdidos,
    Efectividad,
    EfectividadSobreConfirmados,
    Devolucion,
    DiasHastaConfirmar,
    DiasHastaDespachar,
    DiasHastaEntregar,
    DiasHastaDevolver,
    DiasEnCurso,
    FletePromedio,
    ConRecaudo,
    SinRecaudo,
    GananciaNeta,
}

impl From<ColumnaDeLogistica> for Columna {
    fn from(c: ColumnaDeLogistica) -> Self {
        use ColumnaDeLogistica as C;
        match c {
            C::Confirmados => Self::Confirmados,
            C::PorcentajeDelTotal => Self::PorcentajeDelTotal,
            C::EnCurso => Self::EnCurso,
            C::Entregados => Self::Entregados,
            C::Devueltos => Self::Devueltos,
            C::Perdidos => Self::Perdidos,
            C::Efectividad => Self::Efectividad,
            C::EfectividadSobreConfirmados => Self::EfectividadSobreConfirmados,
            C::Devolucion => Self::Devolucion,
            C::DiasHastaConfirmar => Self::DiasHastaConfirmar,
            C::DiasHastaDespachar => Self::DiasHastaDespachar,
            C::DiasHastaEntregar => Self::DiasHastaEntregar,
            C::DiasHastaDevolver => Self::DiasHastaDevolver,
            C::DiasEnCurso => Self::DiasEnCurso,
            C::FletePromedio => Self::FletePromedio,
            C::ConRecaudo => Self::ConRecaudo,
            C::SinRecaudo => Self::SinRecaudo,
            C::GananciaNeta => Self::GananciaNeta,
        }
    }
}

/// Los valores elegidos de cada dimensión, por su clave (vacía o sin ella: todos) (LOG-06).
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub(crate) struct FiltrosDeLogistica {
    #[serde(default)]
    productos: Vec<String>,
    #[serde(default)]
    transportadoras: Vec<String>,
    #[serde(default)]
    departamentos: Vec<String>,
    #[serde(default)]
    ciudades: Vec<String>,
}

/// El rango de una cifra, con sus extremos incluidos (sin uno: abierto) (LOG-10).
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
pub(crate) struct RangoDeLogistica {
    cifra: CifraDeLogistica,
    minimo: Option<f64>,
    maximo: Option<f64>,
}

/// Lo que se pide de la logística: el periodo, la moneda, los filtros, el rango y el mes con que se compara.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub(crate) struct ConsultaDeLogisticaPeticion {
    /// El primer día (AAAA-MM-DD).
    desde: Option<String>,
    /// El último día (AAAA-MM-DD).
    hasta: Option<String>,
    /// La moneda (ISO 4217). Sin ella: la primera de las del periodo.
    moneda: Option<String>,
    #[serde(default)]
    filtros: FiltrosDeLogistica,
    /// Solo en el primer nivel.
    rango: Option<RangoDeLogistica>,
    /// El mes con que se compara (AAAA-MM): el mismo rango de días en ese mes (LOG-05).
    #[schema(example = "2026-11")]
    comparar: Option<String>,
}

impl ConsultaDeLogisticaPeticion {
    fn consulta(&self) -> Result<ConsultaDeLogistica, ErrorReportes> {
        let (desde, hasta) = PeriodoPeticion::de(self.desde.clone(), self.hasta.clone()).fechas()?;
        let rango = self.rango.map(|r| Rango {
            cifra: match r.cifra {
                CifraDeLogistica::Efectividad => Cifra::Efectividad,
                CifraDeLogistica::Devolucion => Cifra::Devolucion,
                CifraDeLogistica::Confirmados => Cifra::Confirmados,
                CifraDeLogistica::FletePromedio => Cifra::FletePromedio,
                CifraDeLogistica::GananciaNeta => Cifra::GananciaNeta,
            },
            minimo: r.minimo,
            maximo: r.maximo,
        });
        if let Some(r) = rango
            && let (Some(min), Some(max)) = (r.minimo, r.maximo)
            && min > max
        {
            return Err(campo_invalido(
                "rango",
                "El mínimo tiene que ser menor que el máximo.",
            ));
        }
        let f = &self.filtros;
        Ok(ConsultaDeLogistica {
            desde,
            hasta,
            moneda: self
                .moneda
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_uppercase),
            filtros: Filtros {
                productos: f.productos.clone(),
                transportadoras: f.transportadoras.clone(),
                departamentos: f.departamentos.clone(),
                ciudades: f.ciudades.clone(),
            },
            rango,
            comparar: self
                .comparar
                .as_deref()
                .map(|m| mes(m, "comparar"))
                .transpose()?
                .map(|m| (m.primer_dia().year(), m.primer_dia().month())),
        })
    }
}

/// Un nivel de una vista.
#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct NivelDeLogisticaPeticion {
    #[serde(flatten)]
    consulta: ConsultaDeLogisticaPeticion,
    vista: DimensionDeLogistica,
    /// Las claves de los niveles de arriba, en orden (vacía o sin ella: el primer nivel).
    #[serde(default)]
    ruta: Vec<String>,
}

/// El Excel de una vista.
#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct ExcelDeLogisticaPeticion {
    #[serde(flatten)]
    consulta: ConsultaDeLogisticaPeticion,
    vista: DimensionDeLogistica,
    /// Las columnas que se ven, en su orden (las de dinero, solo con `ver_valores`).
    columnas: Vec<ColumnaDeLogistica>,
}

/// El periodo y la moneda de las opciones, o del detalle de un producto.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct PeriodoDeLogisticaPeticion {
    /// El primer día (AAAA-MM-DD).
    desde: Option<String>,
    /// El último día (AAAA-MM-DD).
    hasta: Option<String>,
    /// La moneda (ISO 4217).
    moneda: Option<String>,
    /// Solo en el detalle: la clave del producto.
    producto: Option<String>,
}

impl PeriodoDeLogisticaPeticion {
    fn consulta(&self) -> Result<ConsultaDeLogistica, ErrorReportes> {
        ConsultaDeLogisticaPeticion {
            desde: self.desde.clone(),
            hasta: self.hasta.clone(),
            moneda: self.moneda.clone(),
            ..ConsultaDeLogisticaPeticion::default()
        }
        .consulta()
    }
}

/// Lo que se cuenta de unos pedidos confirmados, con sus cifras ya calculadas. El dinero (`flete_promedio`,
/// `con_recaudo`, `sin_recaudo`, `ganancia_neta`), `null` sin `ver_valores`.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct MedidasDeLogisticaRespuesta {
    confirmados: u32,
    /// Por despachar, en camino, en oficina o en novedad.
    en_curso: u32,
    entregados: u32,
    devueltos: u32,
    perdidos: u32,
    /// Entregados ÷ terminados, en %.
    efectividad: Option<f64>,
    /// Entregados ÷ confirmados, en %.
    efectividad_sobre_confirmados: Option<f64>,
    /// Devueltos ÷ confirmados, en %.
    devolucion: Option<f64>,
    /// Los promedios en días, de los que se midieron.
    dias_hasta_confirmar: Option<f64>,
    dias_hasta_despachar: Option<f64>,
    dias_hasta_entregar: Option<f64>,
    dias_hasta_devolver: Option<f64>,
    dias_en_curso: Option<f64>,
    /// En cuántos pedidos se midió cada promedio.
    medidos_hasta_confirmar: u32,
    medidos_hasta_despachar: u32,
    medidos_hasta_entregar: u32,
    medidos_hasta_devolver: u32,
    medidos_en_curso: u32,
    /// En la unidad menor de la moneda.
    flete_promedio: Option<i64>,
    con_recaudo: Option<u32>,
    sin_recaudo: Option<u32>,
    /// La ganancia de los entregados menos los fletes de los devueltos, en la unidad menor.
    ganancia_neta: Option<i64>,
    /// La ganancia de los entregados (la exacta o la estimada), en la unidad menor.
    ganancia_de_entregados: Option<i64>,
    /// Los fletes de los devueltos (lo que cobra Dropi por devolverlos), en la unidad menor.
    devoluciones_cobradas: Option<i64>,
    /// Cuántos entregados tienen ganancia (la exacta o la estimada).
    entregados_con_ganancia: Option<u32>,
    /// CAJ-04 · La suma de los totales de los confirmados, en la unidad menor.
    valor: Option<i64>,
    /// CAJ-04 · Los fletes de lo que sigue en curso (si se devuelve) y su ganancia (si se entrega), en la unidad menor.
    fletes_en_curso: Option<i64>,
    ganancia_en_curso: Option<i64>,
}

impl MedidasDeLogisticaRespuesta {
    fn de(m: &Medidas, valores: bool) -> Self {
        let con = |v| valores.then_some(v);
        Self {
            confirmados: m.pedidos,
            en_curso: m.en_curso,
            entregados: m.entregados,
            devueltos: m.devueltos,
            perdidos: m.perdidos,
            efectividad: m.efectividad(),
            efectividad_sobre_confirmados: m.efectividad_sobre_confirmados(),
            devolucion: m.devolucion(),
            dias_hasta_confirmar: m.confirmar.dias(),
            dias_hasta_despachar: m.despachar.dias(),
            dias_hasta_entregar: m.entregar.dias(),
            dias_hasta_devolver: m.devolver.dias(),
            dias_en_curso: m.tiempo_en_curso.dias(),
            medidos_hasta_confirmar: m.confirmar.medidos,
            medidos_hasta_despachar: m.despachar.medidos,
            medidos_hasta_entregar: m.entregar.medidos,
            medidos_hasta_devolver: m.devolver.medidos,
            medidos_en_curso: m.tiempo_en_curso.medidos,
            flete_promedio: m.flete_promedio().filter(|_| valores),
            con_recaudo: con(m.con_recaudo),
            sin_recaudo: con(m.sin_recaudo),
            ganancia_neta: valores.then(|| m.ganancia_neta()),
            ganancia_de_entregados: valores.then_some(m.ganancia_entregados),
            devoluciones_cobradas: valores.then_some(m.flete_devueltos),
            entregados_con_ganancia: con(m.entregados_con_ganancia),
            valor: valores.then_some(m.valor),
            fletes_en_curso: valores.then_some(m.flete_en_curso),
            ganancia_en_curso: valores.then_some(m.ganancia_en_curso),
        }
    }
}

/// El valor de una fila en su dimensión.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct ValorDeLogisticaRespuesta {
    /// La que se usa en la ruta y en los filtros.
    clave: String,
    nombre: String,
    /// De una ciudad, su departamento.
    detalle: Option<String>,
}

impl From<Valor> for ValorDeLogisticaRespuesta {
    fn from(v: Valor) -> Self {
        Self {
            clave: v.clave,
            nombre: v.nombre,
            detalle: v.detalle,
        }
    }
}

/// Una fila: su valor, sus medidas y, si se compara, las del mes comparado.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct FilaDeLogisticaRespuesta {
    #[serde(flatten)]
    valor: ValorDeLogisticaRespuesta,
    medidas: MedidasDeLogisticaRespuesta,
    antes: Option<MedidasDeLogisticaRespuesta>,
}

fn filas(filas: Vec<Fila>, valores: bool) -> Vec<FilaDeLogisticaRespuesta> {
    filas
        .into_iter()
        .map(|f| FilaDeLogisticaRespuesta {
            medidas: MedidasDeLogisticaRespuesta::de(&f.medidas, valores),
            antes: f.antes.map(|a| MedidasDeLogisticaRespuesta::de(&a, valores)),
            valor: f.valor.into(),
        })
        .collect()
}

/// Una tienda a la que le faltan pedidos de un periodo (LOG-05).
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct TiendaIncompletaRespuesta {
    nombre: String,
    /// El primer día desde el que están todos sus pedidos (AAAA-MM-DD): los de antes no se trajeron de Dropi.
    completa_desde: String,
}

fn incompletas(tiendas: Vec<TiendaIncompleta>) -> Vec<TiendaIncompletaRespuesta> {
    tiendas
        .into_iter()
        .map(|t| TiendaIncompletaRespuesta {
            nombre: t.nombre,
            completa_desde: t.completa_desde.to_string(),
        })
        .collect()
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct NivelDeLogisticaRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// El periodo comparado, si se compara.
    comparado_desde: Option<String>,
    comparado_hasta: Option<String>,
    /// Las monedas del periodo y la de trabajo (`null` si no hay pedidos).
    monedas: Vec<String>,
    moneda: Option<String>,
    /// La dimensión de las filas.
    dimension: DimensionDeLogistica,
    /// Cuántos niveles hay debajo (0 en el último).
    debajo: usize,
    /// De más a menos confirmados.
    filas: Vec<FilaDeLogisticaRespuesta>,
    /// La suma de las filas: la fila de arriba o, en el primer nivel, el total general.
    total: MedidasDeLogisticaRespuesta,
    total_antes: Option<MedidasDeLogisticaRespuesta>,
    /// Las tiendas de trabajo a las que les faltan pedidos del periodo, y del comparado (vacías: están todos).
    incompletas: Vec<TiendaIncompletaRespuesta>,
    incompletas_antes: Vec<TiendaIncompletaRespuesta>,
    /// Quien pregunta ve el dinero (`ver_valores`).
    valores: bool,
}

impl From<NivelDeLogistica> for NivelDeLogisticaRespuesta {
    fn from(n: NivelDeLogistica) -> Self {
        let v = n.valores;
        Self {
            hoy: n.hoy.to_string(),
            desde: n.periodo.desde.to_string(),
            hasta: n.periodo.hasta.to_string(),
            comparado_desde: n.comparado.map(|p| p.desde.to_string()),
            comparado_hasta: n.comparado.map(|p| p.hasta.to_string()),
            monedas: n.monedas,
            moneda: n.moneda,
            dimension: n.nivel.dimension.into(),
            debajo: n.nivel.debajo,
            total: MedidasDeLogisticaRespuesta::de(&n.nivel.total, v),
            total_antes: n
                .nivel
                .total_antes
                .map(|t| MedidasDeLogisticaRespuesta::de(&t, v)),
            filas: filas(n.nivel.filas, v),
            incompletas: incompletas(n.incompletas),
            incompletas_antes: incompletas(n.incompletas_antes),
            valores: v,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct OpcionesDeLogisticaRespuesta {
    hoy: String,
    desde: String,
    hasta: String,
    monedas: Vec<String>,
    moneda: Option<String>,
    /// Por nombre.
    productos: Vec<ValorDeLogisticaRespuesta>,
    transportadoras: Vec<ValorDeLogisticaRespuesta>,
    departamentos: Vec<ValorDeLogisticaRespuesta>,
    ciudades: Vec<ValorDeLogisticaRespuesta>,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct DetalleDeProductoRespuesta {
    desde: String,
    hasta: String,
    moneda: Option<String>,
    nombre: String,
    /// El del catálogo, si el producto está en él y tiene.
    proveedor: Option<String>,
    total: MedidasDeLogisticaRespuesta,
    /// De más a menos confirmados.
    por_transportadora: Vec<FilaDeLogisticaRespuesta>,
    valores: bool,
}

impl From<DetalleDeProducto> for DetalleDeProductoRespuesta {
    fn from(d: DetalleDeProducto) -> Self {
        Self {
            desde: d.periodo.desde.to_string(),
            hasta: d.periodo.hasta.to_string(),
            moneda: d.moneda,
            nombre: d.nombre,
            proveedor: d.proveedor,
            total: MedidasDeLogisticaRespuesta::de(&d.total, d.valores),
            por_transportadora: filas(d.por_transportadora, d.valores),
            valores: d.valores,
        }
    }
}

fn opciones(o: Opciones) -> [Vec<ValorDeLogisticaRespuesta>; 4] {
    let lista = |v: Vec<Valor>| v.into_iter().map(Into::into).collect();
    [
        lista(o.productos),
        lista(o.transportadoras),
        lista(o.departamentos),
        lista(o.ciudades),
    ]
}

/// Un nivel de la logística (LOG-01 a LOG-05, LOG-07, LOG-10): de los pedidos confirmados creados en el periodo (también
/// los borrados), en la tienda y la moneda de trabajo, las filas de la dimensión que sigue a la ruta en la vista, con
/// cómo terminaron, sus tiempos, sus efectividades y su dinero, y su total (la suma de las filas). Con `comparar`, lo
/// del mismo rango de días en ese mes. Con un rango, solo las filas del primer nivel que caen en él. Pide
/// `ver_pedidos`; el dinero, `ver_valores`.
#[utoipa::path(post, path = "/logistica", tag = "reportes", request_body = NivelDeLogisticaPeticion,
    responses((status = 200, description = "Correcto", body = NivelDeLogisticaRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha, un mes, una moneda, un rango o una ruta inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn nivel_de_logistica(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    CuerpoJson(p): CuerpoJson<NivelDeLogisticaPeticion>,
) -> Result<Json<NivelDeLogisticaRespuesta>, ErrorHttp> {
    let consulta = p.consulta.consulta()?;
    let nivel = casos
        .logistica(&actor, &consulta, p.vista.into(), &p.ruta)
        .await?;
    Ok(Json(nivel.into()))
}

/// Lo que se puede elegir en los filtros de la logística (LOG-06): los productos, transportadoras, departamentos y
/// ciudades de los pedidos confirmados del periodo, en la tienda y la moneda de trabajo, por nombre. Pide
/// `ver_pedidos`.
#[utoipa::path(get, path = "/logistica/opciones", tag = "reportes", params(PeriodoDeLogisticaPeticion),
    responses((status = 200, description = "Correcto", body = OpcionesDeLogisticaRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha o una moneda inválidas (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn opciones_de_logistica(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<PeriodoDeLogisticaPeticion>,
) -> Result<Json<OpcionesDeLogisticaRespuesta>, ErrorHttp> {
    let consulta = p.consulta()?;
    let o = casos.opciones_de_logistica(&actor, &consulta).await?;
    let [productos, transportadoras, departamentos, ciudades] = opciones(o.opciones);
    Ok(Json(OpcionesDeLogisticaRespuesta {
        hoy: o.hoy.to_string(),
        desde: o.periodo.desde.to_string(),
        hasta: o.periodo.hasta.to_string(),
        monedas: o.monedas,
        moneda: o.moneda,
        productos,
        transportadoras,
        departamentos,
        ciudades,
    }))
}

/// El detalle de un producto en la logística (LOG-08): su proveedor, cómo terminaron sus pedidos confirmados del
/// periodo, su dinero (con `ver_valores`) y lo mismo por transportadora. Pide `ver_pedidos`.
#[utoipa::path(get, path = "/logistica/producto", tag = "reportes", params(PeriodoDeLogisticaPeticion),
    responses((status = 200, description = "Correcto", body = DetalleDeProductoRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "Sin pedidos de ese producto en el periodo (producto_no_encontrado)", content_type = "application/problem+json"),
              (status = 422, description = "Sin producto, o una fecha o una moneda inválidas (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn producto_de_logistica(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<PeriodoDeLogisticaPeticion>,
) -> Result<Json<DetalleDeProductoRespuesta>, ErrorHttp> {
    let consulta = p.consulta()?;
    let clave = p
        .producto
        .as_deref()
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| campo_invalido("producto", "Elige un producto."))?;
    let detalle = casos.producto_de_logistica(&actor, &consulta, clave).await?;
    Ok(Json(detalle.into()))
}

/// Descargar en Excel la vista de logística (LOG-09): el árbol completo, cada fila con su nivel, con los filtros, el
/// rango y las columnas que se ven (las de dinero, solo con `ver_valores`) y, si se compara, las del mes comparado; al
/// final, el total. Pide `exportar`.
#[utoipa::path(post, path = "/logistica/exportacion.xlsx", tag = "reportes", request_body = ExcelDeLogisticaPeticion,
    responses((status = 200, description = "El libro de Excel", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
              (status = 403, description = "Sin `ver_pedidos` o sin `exportar` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn excel_de_logistica(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    CuerpoJson(p): CuerpoJson<ExcelDeLogisticaPeticion>,
) -> Result<Response, ErrorHttp> {
    let consulta = p.consulta.consulta()?;
    let columnas: Vec<Columna> = p.columnas.into_iter().map(Into::into).collect();
    let archivo = casos
        .exportar_logistica(&actor, &consulta, p.vista.into(), &columnas)
        .await?;
    Ok(descarga(&archivo.nombre, TIPO_XLSX, archivo.contenido))
}
