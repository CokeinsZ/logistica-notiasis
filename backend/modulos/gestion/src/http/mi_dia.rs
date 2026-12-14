//! Mi día (GES-01 a GES-04, GES-12, GES-13) y «Por pasar a Dropi» (GES-20).

use axum::Json;
use axum::extract::State;
use nucleo::texto::normalizar;
use nucleo::{ErrorDeCampo, IdUsuario};
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{
    AlertaPrecioRespuesta, AlertasDelPedidoRespuesta, AsignacionRespuesta, CuentaDePedidosRespuesta, Estado,
    EstadoGestionRespuesta, GestionRespuesta, NotaRespuesta, PedidoGestionRespuesta, PersonaRespuesta, color,
};
use crate::aplicacion::ErrorGestion;
use crate::aplicacion::mi_dia::{ConsultaMiDia, Ver};
use crate::aplicacion::puertos::Resultados;
use crate::dominio::mi_dia::{Criterios, Filtro, HASTA_EL_DIA};
use crate::dominio::{Busqueda, Color};

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ConsultaMiDiaPeticion {
    /// De quién son el progreso y el resultado: `equipo` o el ID de una persona (solo un administrador ve a
    /// otros). Sin él, el administrador ve al equipo y los demás a sí mismos.
    ver: Option<String>,
    /// `todos` (la ruta), `sin_gestion`, `aviso_1`, `aviso_2`, `esperando_anticipo`, `programados` o `viejos` (los
    /// que pasaron del «Día 7», para el apartado de Pedidos).
    filtro: Option<String>,
    /// `dia_1`, `dia_2` o `dia_3`.
    color: Option<String>,
    /// El nombre del producto (como sale en `productos`).
    producto: Option<String>,
    /// Número, nombre, ciudad, departamento, producto, dirección o parte del celular. Lo buscado sale aunque haya
    /// pasado del «Día 7».
    q: Option<String>,
}

fn filtro(clave: &str) -> Option<Filtro> {
    Some(match clave {
        "todos" => Filtro::Todos,
        "sin_gestion" => Filtro::SinGestion,
        "aviso_1" => Filtro::Aviso1,
        "aviso_2" => Filtro::Aviso2,
        "esperando_anticipo" => Filtro::EsperandoAnticipo,
        "programados" => Filtro::Programados,
        "viejos" => Filtro::Viejos,
        _ => return None,
    })
}

impl ConsultaMiDiaPeticion {
    fn consulta(self) -> Result<ConsultaMiDia, ErrorGestion> {
        let mut errores = Vec::new();
        let ver = match self.ver.as_deref().map(str::trim) {
            None | Some("") => None,
            Some("equipo") => Some(Ver::Equipo),
            Some(id) => match id.parse::<i64>() {
                Ok(id) if id > 0 => Some(Ver::Persona(IdUsuario::nuevo(id))),
                _ => {
                    errores.push(ErrorDeCampo::nuevo("ver", "Elige «equipo» o una persona."));
                    None
                }
            },
        };
        let filtro = match self.filtro.as_deref().filter(|f| !f.is_empty()) {
            None => Filtro::Todos,
            Some(clave) => filtro(clave).unwrap_or_else(|| {
                errores.push(ErrorDeCampo::nuevo("filtro", "Ese filtro no existe."));
                Filtro::Todos
            }),
        };
        let color = match self.color.as_deref().filter(|c| !c.is_empty()) {
            None => None,
            Some(clave) => {
                let color = Color::desde_clave(clave);
                if color.is_none() {
                    errores.push(ErrorDeCampo::nuevo("color", "Elige dia_1, dia_2 o dia_3."));
                }
                color
            }
        };
        if !errores.is_empty() {
            return Err(ErrorGestion::Datos(errores));
        }
        Ok(ConsultaMiDia {
            ver,
            criterios: Criterios {
                filtro,
                color,
                producto: self.producto.as_deref().map(normalizar).filter(|p| !p.is_empty()),
                busqueda: Busqueda::nueva(self.q.as_deref().unwrap_or_default()),
            },
        })
    }
}

/// Cuántos hay en cada filtro (sobre todos los pendientes).
#[derive(Serialize, ToSchema)]
pub(crate) struct ConteosRespuesta {
    /// Los de la ruta del día.
    todos: usize,
    sin_gestion: usize,
    aviso_1: usize,
    aviso_2: usize,
    esperando_anticipo: usize,
    /// Todos los programados, también los de otro día.
    programados: usize,
    /// Programados para hoy (están en la ruta).
    programados_hoy: usize,
    /// Marcados que Dropi aún muestra pendientes.
    por_pasar_a_dropi: usize,
    /// Los que pasaron del «Día 7» sin marca: no están en Mi día (salvo que se busquen), sino en Pedidos.
    viejos: usize,
}

/// Un color de la ruta del día (primero los más viejos).
#[derive(Serialize, ToSchema)]
pub(crate) struct PasoRespuesta {
    #[schema(example = "dia_3")]
    color: &'static str,
    total: usize,
    sin_gestion: usize,
    hechos_hoy: usize,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoEnRutaRespuesta {
    nombre: String,
    pedidos: usize,
}

/// «Trabajados hoy X de N».
#[derive(Serialize, ToSchema)]
pub(crate) struct ProgresoRespuesta {
    hechos: u32,
    total: u32,
}

/// Un resultado por pedido: confirmado gana a cancelado y este a gestionado.
#[derive(Serialize, ToSchema)]
pub(crate) struct ResultadosRespuesta {
    confirmados: u32,
    cancelados: u32,
    gestionados: u32,
    total: u32,
}

impl From<Resultados> for ResultadosRespuesta {
    fn from(r: Resultados) -> Self {
        Self {
            confirmados: r.confirmados,
            cancelados: r.cancelados,
            gestionados: r.gestionados,
            total: r.total(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct NotasDeTarjetaRespuesta {
    cuantas: u32,
    ultima: NotaRespuesta,
}

/// Un pedido pendiente en Mi día.
#[derive(Serialize, ToSchema)]
pub(crate) struct TarjetaRespuesta {
    pedido: PedidoGestionRespuesta,
    #[schema(example = "dia_2")]
    color: &'static str,
    /// Días desde que se creó (0: hoy).
    dias: i32,
    estado: EstadoGestionRespuesta,
    /// Programado para hoy (o para un día que ya pasó).
    programado_para_hoy: bool,
    alerta_precio: Option<AlertaPrecioRespuesta>,
    /// GES-14 · Las demás alertas.
    alertas: AlertasDelPedidoRespuesta,
    notas: Option<NotasDeTarjetaRespuesta>,
    /// Quién lo tiene: tomado, repartido o asignado a mano.
    asignacion: Option<AsignacionRespuesta>,
    /// En el Mi día de una persona, otra lo está gestionando (va al final de su color).
    tomado_por_otra: bool,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct MiDiaRespuesta {
    /// El día de la empresa.
    hoy: String,
    /// Mi día muestra hasta este «Día» (el 1 es hoy); lo más viejo sale con el filtro `viejos` o si se busca.
    #[schema(example = 7)]
    hasta_el_dia: i32,
    /// De quién son el progreso y el resultado: `null`, del equipo.
    ver: Option<i64>,
    /// A quiénes puede ver un administrador (vacío para los demás), por nombre.
    personas: Vec<PersonaRespuesta>,
    conteos: ConteosRespuesta,
    /// Rojo, amarillo y verde.
    ruta: Vec<PasoRespuesta>,
    /// Los productos de la ruta, de más a menos pedidos.
    productos: Vec<ProductoEnRutaRespuesta>,
    progreso: ProgresoRespuesta,
    hoy_resultados: ResultadosRespuesta,
    /// Hasta 300.
    tarjetas: Vec<TarjetaRespuesta>,
    /// Cuántos cumplen los filtros.
    coinciden: usize,
    /// El anticipo que se pide (ajustes).
    monto_anticipo: Option<i64>,
    /// Las cuentas que atiende la persona, por país y nombre, si la empresa repartió las cuentas o los países entre
    /// quienes confirman; `null`: atiende todas.
    atiende: Option<Vec<CuentaDePedidosRespuesta>>,
}

/// Mi día (GES-01 a GES-04): los pendientes de la ruta con su semáforo (hasta el «Día 7»), los conteos, el
/// progreso y el resultado de hoy. Con `filtro=viejos`, los que pasaron del «Día 7» (el apartado de Pedidos). Pide
/// `gestionar_pedidos`.
#[utoipa::path(get, path = "/mi-dia", tag = "gestion", params(ConsultaMiDiaPeticion),
    responses((status = 200, description = "Correcto", body = MiDiaRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos`, o ver a otra persona sin ser administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Un filtro que no existe (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn mi_dia(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(consulta): Consulta<ConsultaMiDiaPeticion>,
) -> Result<Json<MiDiaRespuesta>, ErrorHttp> {
    let dia = casos.mi_dia(&actor, consulta.consulta()?).await?;
    let nombres = &dia.nombres;
    let vista = dia.vista;
    Ok(Json(MiDiaRespuesta {
        hoy: dia.hoy.to_string(),
        hasta_el_dia: HASTA_EL_DIA,
        ver: match dia.ver {
            Ver::Persona(u) => Some(u.valor()),
            Ver::Equipo => None,
        },
        personas: dia.personas.into_iter().map(PersonaRespuesta::de).collect(),
        conteos: ConteosRespuesta {
            todos: dia.conteos.todos,
            sin_gestion: dia.conteos.sin_gestion,
            aviso_1: dia.conteos.aviso_1,
            aviso_2: dia.conteos.aviso_2,
            esperando_anticipo: dia.conteos.esperando_anticipo,
            programados: dia.conteos.programados,
            programados_hoy: dia.conteos.programados_hoy,
            por_pasar_a_dropi: dia.conteos.por_pasar_a_dropi,
            viejos: dia.conteos.viejos,
        },
        ruta: dia
            .ruta
            .iter()
            .map(|p| PasoRespuesta {
                color: color(p.color),
                total: p.total,
                sin_gestion: p.sin_gestion,
                hechos_hoy: p.hechos_hoy,
            })
            .collect(),
        productos: dia
            .productos
            .into_iter()
            .map(|p| ProductoEnRutaRespuesta {
                nombre: p.nombre,
                pedidos: p.pedidos,
            })
            .collect(),
        progreso: ProgresoRespuesta {
            hechos: dia.progreso.hechos,
            total: dia.progreso.total,
        },
        hoy_resultados: dia.hoy_resultados.into(),
        tarjetas: dia
            .tarjetas
            .into_iter()
            .map(|t| {
                let p = t.pendiente;
                TarjetaRespuesta {
                    tomado_por_otra: p.tomado_por_otra,
                    asignacion: t.asignacion.map(|a| AsignacionRespuesta::de(a, nombres)),
                    color: color(p.color),
                    dias: p.dias,
                    programado_para_hoy: p.programado_para_hoy(dia.hoy),
                    estado: EstadoGestionRespuesta::de(p.estado, nombres),
                    pedido: PedidoGestionRespuesta::de(p.pedido, vista),
                    alerta_precio: t.alerta_precio.map(Into::into),
                    alertas: t.alertas.into(),
                    notas: t.notas.map(|n| NotasDeTarjetaRespuesta {
                        cuantas: n.cuantas,
                        ultima: NotaRespuesta::de(n.ultima, None, nombres),
                    }),
                }
            })
            .collect(),
        coinciden: dia.coinciden,
        monto_anticipo: vista.valores.then_some(dia.monto_anticipo),
        atiende: dia
            .atiende
            .map(|cuentas| cuentas.into_iter().map(Into::into).collect()),
    }))
}

/// Un pedido marcado que Dropi aún muestra pendiente.
#[derive(Serialize, ToSchema)]
pub(crate) struct PorPasarRespuesta {
    pedido: PedidoGestionRespuesta,
    marca: GestionRespuesta,
    /// Minutos desde la marca.
    minutos: i64,
    /// Ya pasó la espera de los ajustes: a quien marcó le llegó el aviso.
    demorado: bool,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct BandejaPorPasarRespuesta {
    /// De la marca más vieja a la más nueva.
    pedidos: Vec<PorPasarRespuesta>,
    /// La espera de los ajustes, en minutos.
    minutos_espera: u16,
}

/// «Por pasar a Dropi» (GES-20): lo marcado como confirmado o cancelado que Dropi aún muestra pendiente, con el
/// número para buscarlo en dropi.co. Sale solo cuando la sincronización trae el cambio. Pide
/// `gestionar_pedidos`.
#[utoipa::path(get, path = "/por-pasar-a-dropi", tag = "gestion",
    responses((status = 200, description = "Correcto", body = BandejaPorPasarRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn por_pasar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<BandejaPorPasarRespuesta>, ErrorHttp> {
    let bandeja = casos.por_pasar(&actor).await?;
    let espera = i64::from(bandeja.minutos_espera);
    Ok(Json(BandejaPorPasarRespuesta {
        pedidos: bandeja
            .pedidos
            .into_iter()
            .map(|p| PorPasarRespuesta {
                demorado: p.minutos >= espera,
                minutos: p.minutos,
                marca: GestionRespuesta::de(p.marca, &bandeja.nombres),
                pedido: PedidoGestionRespuesta::de(p.pedido, bandeja.vista),
            })
            .collect(),
        minutos_espera: bandeja.minutos_espera,
    }))
}
