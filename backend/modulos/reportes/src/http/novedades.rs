//! El análisis de novedades (NOV-02 a NOV-05, fase 12): `GET /novedades/analisis`.

use axum::Json;
use axum::extract::State;
use nucleo::ErrorDeCampo;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{Estado, PeriodoPeticion};
use crate::aplicacion::ErrorReportes;
use crate::dominio::novedades::{Conteo, DeMotivo, DeTransportadora, Desenlace, Filtro, Motivo};

/// Qué clase de motivo es.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TipoDeMotivo {
    /// Uno de los motivos de la empresa (o, en lo borrado, el nombre que tenía).
    Regla,
    /// Con texto, pero ninguna regla lo reconoce.
    Otros,
    /// La transportadora no dijo nada.
    SinTexto,
}

/// El periodo y lo que se eligió en los filtros.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct AnalisisDeNovedadesPeticion {
    /// El primer día (AAAA-MM-DD).
    desde: Option<String>,
    /// El último día (AAAA-MM-DD).
    hasta: Option<String>,
    /// Solo esta transportadora (como sale en la respuesta).
    transportadora: Option<String>,
    /// Solo este motivo de la empresa, por su nombre.
    motivo: Option<String>,
    /// Solo los que ninguna regla reconoce (`otros`) o los que llegaron sin texto (`sin_texto`). No va con `motivo`.
    sin_motivo: Option<TipoDeMotivo>,
}

impl AnalisisDeNovedadesPeticion {
    fn filtro(&self) -> Result<Filtro, ErrorReportes> {
        let motivo = match (self.motivo.as_deref().map(str::trim), self.sin_motivo) {
            (Some(m), None) if !m.is_empty() => Some(Motivo::Regla(m.to_owned())),
            (Some(m), Some(_)) if !m.is_empty() => {
                return Err(ErrorReportes::Datos(vec![ErrorDeCampo::nuevo(
                    "sin_motivo",
                    "Elige un motivo o «sin motivo», no los dos.",
                )]));
            }
            (_, Some(TipoDeMotivo::Otros)) => Some(Motivo::Otros),
            (_, Some(TipoDeMotivo::SinTexto)) => Some(Motivo::SinTexto),
            (_, Some(TipoDeMotivo::Regla)) => {
                return Err(ErrorReportes::Datos(vec![ErrorDeCampo::nuevo(
                    "sin_motivo",
                    "Escribe `otros` o `sin_texto`.",
                )]));
            }
            _ => None,
        };
        Ok(Filtro {
            transportadora: self
                .transportadora
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            motivo,
        })
    }
}

/// Cómo van unos pedidos que pasaron por novedad, por su grupo de hoy.
#[derive(Serialize, ToSchema)]
pub(crate) struct DesenlaceRespuesta {
    /// Recuperados.
    entregados: u32,
    devueltos: u32,
    /// En camino, en oficina o de nuevo en novedad.
    en_curso: u32,
    /// Indemnizados o perdidos.
    perdidos: u32,
}

impl From<Desenlace> for DesenlaceRespuesta {
    fn from(d: Desenlace) -> Self {
        Self {
            entregados: d.entregados,
            devueltos: d.devueltos,
            en_curso: d.en_curso,
            perdidos: d.perdidos,
        }
    }
}

/// Los pedidos que pasaron por novedad (de una transportadora, un motivo o todos).
#[derive(Serialize, ToSchema)]
pub(crate) struct ConteoDeNovedadesRespuesta {
    /// Los pedidos que pasaron por novedad (la suma de `desenlace`).
    pedidos: u32,
    /// Cuántas veces entraron en novedad.
    novedades: u32,
    /// Cómo terminaron.
    desenlace: DesenlaceRespuesta,
    /// Los que tuvieron solución en su última novedad (en Dropi o en el seguimiento, contados una vez).
    con_solucion: DesenlaceRespuesta,
    sin_solucion: DesenlaceRespuesta,
    /// A los que el equipo les registró alguna gestión de novedad en el seguimiento.
    gestionados: DesenlaceRespuesta,
    sin_gestion: DesenlaceRespuesta,
}

impl From<Conteo> for ConteoDeNovedadesRespuesta {
    fn from(c: Conteo) -> Self {
        Self {
            pedidos: c.pedidos(),
            novedades: c.novedades,
            desenlace: c.desenlace.into(),
            con_solucion: c.con_solucion.into(),
            sin_solucion: c.sin_solucion.into(),
            gestionados: c.gestionados.into(),
            sin_gestion: c.sin_gestion.into(),
        }
    }
}

/// Un motivo: uno de la empresa (con su nombre), «otros» o «sin texto».
#[derive(Serialize, ToSchema)]
pub(crate) struct MotivoAnalizadoRespuesta {
    tipo: TipoDeMotivo,
    /// El nombre, si es de la empresa.
    #[schema(example = "No contesta")]
    nombre: Option<String>,
}

impl From<Motivo> for MotivoAnalizadoRespuesta {
    fn from(m: Motivo) -> Self {
        match m {
            Motivo::Regla(nombre) => Self {
                tipo: TipoDeMotivo::Regla,
                nombre: Some(nombre),
            },
            Motivo::Otros => Self {
                tipo: TipoDeMotivo::Otros,
                nombre: None,
            },
            Motivo::SinTexto => Self {
                tipo: TipoDeMotivo::SinTexto,
                nombre: None,
            },
        }
    }
}

/// Un motivo con sus pedidos.
#[derive(Serialize, ToSchema)]
pub(crate) struct NovedadesDeMotivoRespuesta {
    motivo: MotivoAnalizadoRespuesta,
    conteo: ConteoDeNovedadesRespuesta,
}

impl From<DeMotivo> for NovedadesDeMotivoRespuesta {
    fn from(m: DeMotivo) -> Self {
        Self {
            motivo: m.motivo.into(),
            conteo: m.conteo.into(),
        }
    }
}

/// Una transportadora con sus enviados, los que pasaron por novedad y sus motivos.
#[derive(Serialize, ToSchema)]
pub(crate) struct NovedadesDeTransportadoraRespuesta {
    #[schema(example = "ENVIA")]
    nombre: String,
    /// Los pedidos que recogió.
    enviados: u32,
    conteo: ConteoDeNovedadesRespuesta,
    /// Un pedido cuenta en cada motivo que tuvo: no suman `conteo`.
    motivos: Vec<NovedadesDeMotivoRespuesta>,
}

impl From<DeTransportadora> for NovedadesDeTransportadoraRespuesta {
    fn from(t: DeTransportadora) -> Self {
        Self {
            nombre: t.nombre,
            enviados: t.enviados,
            conteo: t.conteo.into(),
            motivos: t.motivos.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct AnalisisDeNovedadesRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Los pedidos que recogieron las transportadoras (las del filtro).
    enviados: u32,
    total: ConteoDeNovedadesRespuesta,
    /// La de más pedidos que pasaron por novedad (`null` si ninguno pasó).
    transportadora_con_mas: Option<String>,
    /// El motivo de la empresa más repetido, en pedidos (`null` si no hay: «otros» y «sin texto» no cuentan).
    motivo_mas_repetido: Option<String>,
    /// De más a menos enviados, también las que no tuvieron novedades.
    transportadoras: Vec<NovedadesDeTransportadoraRespuesta>,
    /// De todas las transportadoras: los de la empresa de más a menos pedidos y al final «otros» y «sin texto».
    motivos: Vec<NovedadesDeMotivoRespuesta>,
    /// Para los filtros: todas las del periodo, sin filtrar.
    transportadoras_disponibles: Vec<String>,
    motivos_disponibles: Vec<MotivoAnalizadoRespuesta>,
}

/// El análisis de novedades (NOV-02 a NOV-05): de los pedidos creados en el periodo que la transportadora ya recogió
/// (también los borrados), en la tienda de trabajo, cuántos pasaron por novedad en cada transportadora, por qué
/// motivo, con o sin solución (en Dropi o en el seguimiento), gestionados o no y cómo terminaron. Sin fechas, los de
/// hoy; hasta dos años. Pide `ver_pedidos`.
#[utoipa::path(get, path = "/novedades/analisis", tag = "reportes", params(AnalisisDeNovedadesPeticion),
    responses((status = 200, description = "Correcto", body = AnalisisDeNovedadesRespuesta),
              (status = 403, description = "Sin `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, al revés, un periodo de más de dos años o un motivo y «sin motivo» a la vez (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn analisis_de_novedades(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<AnalisisDeNovedadesPeticion>,
) -> Result<Json<AnalisisDeNovedadesRespuesta>, ErrorHttp> {
    let (desde, hasta) = PeriodoPeticion::de(p.desde.clone(), p.hasta.clone()).fechas()?;
    let filtro = p.filtro()?;
    let r = casos.analisis_de_novedades(&actor, desde, hasta, filtro).await?;
    let a = r.analisis;
    Ok(Json(AnalisisDeNovedadesRespuesta {
        hoy: r.hoy.to_string(),
        desde: r.periodo.desde.to_string(),
        hasta: r.periodo.hasta.to_string(),
        enviados: a.enviados,
        total: a.total.into(),
        transportadora_con_mas: a.mayor_transportadora().map(|t| t.nombre.clone()),
        motivo_mas_repetido: a.mayor_motivo().and_then(|m| match &m.motivo {
            Motivo::Regla(nombre) => Some(nombre.clone()),
            _ => None,
        }),
        transportadoras: a.transportadoras.into_iter().map(Into::into).collect(),
        motivos: a.motivos.into_iter().map(Into::into).collect(),
        transportadoras_disponibles: a.transportadoras_disponibles,
        motivos_disponibles: a.motivos_disponibles.into_iter().map(Into::into).collect(),
    }))
}
