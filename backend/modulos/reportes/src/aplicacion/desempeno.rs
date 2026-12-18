//! REP-05 · El desempeño del equipo, con `ver_desempeno`: hoy por franja, y día por día con los «sin marcar» (como
//! `desempeno_` del sistema anterior). REP-07 · Los motivos de cancelación del equipo, por producto. REP-06 · La
//! efectividad real de cada persona: de lo que confirmó, cuánto se entregó.
//!
//! Cada pedido cuenta una vez por día y por persona (y una vez para el equipo): confirmado gana a cancelado y este
//! a gestionado; la hora del que gana decide la franja.

use std::collections::HashMap;

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::{Date, Time};
use nucleo::IdUsuario;
use nucleo::texto::normalizar;

use super::puertos::{FilaDeResultados, SinMarcar};
use super::{CasosDeUso, ErrorReportes};
use crate::dominio::cancelaciones::{ResumenDeCancelados, ValorDeMotivo};
use crate::dominio::efectividad::Efectividad;
use crate::dominio::{Cifras, CifrasDelDia, Periodo, rango_de_desempeno};

/// REP-05 · Lo de hoy, del equipo y de cada persona (sin compararlo con ayer, a pedido del dueño el 09/12/2026).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DesempenoDeHoy {
    /// El día de la empresa.
    pub(crate) hoy: Date,
    /// La hora de la empresa.
    pub(crate) hora: Time,
    /// Por nombre.
    pub(crate) personas: Vec<(IdUsuario, String)>,
    pub(crate) equipo: CifrasDelDia,
    /// Una por cada una de `personas`, en el mismo orden.
    pub(crate) por_persona: Vec<CifrasDelDia>,
}

/// Un día del desempeño.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiaDeDesempeno {
    pub(crate) fecha: Date,
    pub(crate) equipo: Cifras,
    /// Solo las personas con algo ese día, en el orden de `personas`.
    pub(crate) por_persona: Vec<(IdUsuario, Cifras)>,
    /// Las salidas de pendiente que nadie marcó.
    pub(crate) sin_marcar: SinMarcar,
}

/// REP-05 · El desempeño día por día.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DesempenoPorDia {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    /// Por nombre.
    pub(crate) personas: Vec<(IdUsuario, String)>,
    /// Todos los días del periodo, del más nuevo al más viejo.
    pub(crate) dias: Vec<DiaDeDesempeno>,
}

/// REP-07 · Los motivos de cancelación del periodo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MotivosDeCancelacion {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    pub(crate) resumen: ResumenDeCancelados,
    /// DIN-06 · Con `ver_valores`: el valor de los cancelados de cada motivo, por moneda (sin los retirados).
    pub(crate) valores: Option<Vec<ValorDeMotivo>>,
}

/// REP-06 · La efectividad real del periodo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EfectividadReal {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    /// Las personas con pedidos confirmados en el periodo, por nombre (vacío si ya no se conoce).
    pub(crate) personas: Vec<(IdUsuario, String, Efectividad)>,
    /// Las salidas confirmadas que nadie marcó.
    pub(crate) sin_marcar: Efectividad,
    /// Las personas y lo sin marcar: cada pedido cuenta una vez.
    pub(crate) equipo: Efectividad,
}

fn usuarios(filas: &[FilaDeResultados]) -> Vec<IdUsuario> {
    filas.iter().filter_map(|f| f.usuario).collect()
}

fn indice(personas: &[(IdUsuario, String)]) -> HashMap<IdUsuario, usize> {
    personas.iter().enumerate().map(|(i, (u, _))| (*u, i)).collect()
}

impl<C: Send> CasosDeUso<C> {
    /// REP-05 · Lo de hoy, en total y por franja.
    pub(crate) async fn desempeno_de_hoy(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<DesempenoDeHoy, ErrorReportes> {
        Self::exigir(actor, Permiso::VerDesempeno)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (_, ahora) = self.momento(&mut c, empresa).await?;
        let (hoy, hora) = (ahora.date(), ahora.time());
        let filas = self
            .repositorio
            .resultados(
                &mut c,
                empresa,
                Periodo {
                    desde: hoy,
                    hasta: hoy,
                },
                actor.tienda(),
            )
            .await?;
        let personas = self.personas(&mut c, empresa, usuarios(&filas)).await?;
        self.transacciones.confirmar(c).await?;

        let indice = indice(&personas);
        let mut equipo = CifrasDelDia::default();
        let mut por_persona = vec![CifrasDelDia::default(); personas.len()];
        for f in &filas {
            let destino = match f.usuario {
                None => &mut equipo,
                Some(u) => match indice.get(&u) {
                    Some(&i) => &mut por_persona[i],
                    None => continue,
                },
            };
            destino.sumar(f.resultado, f.franja, f.pedidos);
        }
        Ok(DesempenoDeHoy {
            hoy,
            hora,
            personas,
            equipo,
            por_persona,
        })
    }

    /// REP-05 · Día por día: por omisión los últimos 7 días; hasta 120 días antes de `hasta`.
    pub(crate) async fn desempeno_por_dia(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<DesempenoPorDia, ErrorReportes> {
        Self::exigir(actor, Permiso::VerDesempeno)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (_, ahora) = self.momento(&mut c, empresa).await?;
        let hoy = ahora.date();
        let periodo = rango_de_desempeno(desde, hasta, hoy)?;
        let filas = self
            .repositorio
            .resultados(&mut c, empresa, periodo, actor.tienda())
            .await?;
        let sin_marcar: HashMap<Date, SinMarcar> = self
            .repositorio
            .sin_marcar(&mut c, empresa, periodo, actor.tienda())
            .await?
            .into_iter()
            .collect();
        let personas = self.personas(&mut c, empresa, usuarios(&filas)).await?;
        self.transacciones.confirmar(c).await?;

        let indice = indice(&personas);
        let mut equipo: HashMap<Date, Cifras> = HashMap::new();
        let mut por_persona: HashMap<Date, Vec<Option<Cifras>>> = HashMap::new();
        for f in &filas {
            match f.usuario {
                None => equipo.entry(f.fecha).or_default().sumar(f.resultado, f.pedidos),
                Some(u) => {
                    if let Some(&i) = indice.get(&u) {
                        let del_dia = por_persona
                            .entry(f.fecha)
                            .or_insert_with(|| vec![None; personas.len()]);
                        del_dia[i]
                            .get_or_insert_with(Cifras::default)
                            .sumar(f.resultado, f.pedidos);
                    }
                }
            }
        }
        let dias = periodo
            .dias_al_reves()
            .into_iter()
            .map(|fecha| DiaDeDesempeno {
                fecha,
                equipo: equipo.get(&fecha).copied().unwrap_or_default(),
                por_persona: por_persona
                    .remove(&fecha)
                    .unwrap_or_default()
                    .into_iter()
                    .zip(&personas)
                    .filter_map(|(cifras, (u, _))| cifras.map(|c| (*u, c)))
                    .collect(),
                sin_marcar: sin_marcar.get(&fecha).copied().unwrap_or_default(),
            })
            .collect();
        Ok(DesempenoPorDia {
            hoy,
            periodo,
            personas,
            dias,
        })
    }

    /// REP-07 · Los pedidos que el equipo canceló, por motivo y por producto, en el rango del desempeño por día
    /// (por omisión los últimos 7 días; hasta 120 días antes de `hasta`).
    pub(crate) async fn motivos_de_cancelacion(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<MotivosDeCancelacion, ErrorReportes> {
        Self::exigir(actor, Permiso::VerDesempeno)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (_, ahora) = self.momento(&mut c, empresa).await?;
        let hoy = ahora.date();
        let periodo = rango_de_desempeno(desde, hasta, hoy)?;
        let filas = self
            .repositorio
            .cancelados(&mut c, empresa, periodo, actor.tienda())
            .await?;
        let valores = if actor.puede(Permiso::VerValores) {
            Some(
                self.repositorio
                    .valor_de_cancelados(&mut c, empresa, periodo, actor.tienda())
                    .await?,
            )
        } else {
            None
        };
        self.transacciones.confirmar(c).await?;
        Ok(MotivosDeCancelacion {
            hoy,
            periodo,
            resumen: ResumenDeCancelados::de(filas),
            valores,
        })
    }

    /// REP-06 · De los pedidos que salieron confirmados de pendiente en el periodo (cada uno en su última salida
    /// confirmada), cómo van hoy, por quien los marcó. El periodo es el del desempeño por día: por omisión los
    /// últimos 7 días; hasta 120 días antes de `hasta`.
    pub(crate) async fn efectividad_real(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<EfectividadReal, ErrorReportes> {
        Self::exigir(actor, Permiso::VerDesempeno)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (_, ahora) = self.momento(&mut c, empresa).await?;
        let hoy = ahora.date();
        let periodo = rango_de_desempeno(desde, hasta, hoy)?;
        let filas = self
            .repositorio
            .confirmados_por_persona(&mut c, empresa, periodo, actor.tienda())
            .await?;
        let mut sin_marcar = Efectividad::default();
        let mut por_persona: HashMap<IdUsuario, Efectividad> = HashMap::new();
        for f in &filas {
            let e = Efectividad::de(&f.grupos);
            match f.usuario {
                None => sin_marcar += e,
                Some(u) => *por_persona.entry(u).or_default() += e,
            }
        }
        let usuarios: Vec<IdUsuario> = por_persona.keys().copied().collect();
        let nombres = if usuarios.is_empty() {
            HashMap::new()
        } else {
            self.equipo.nombres(&mut c, empresa, &usuarios).await?
        };
        self.transacciones.confirmar(c).await?;

        let mut equipo = sin_marcar;
        let mut personas: Vec<(IdUsuario, String, Efectividad)> = por_persona
            .into_iter()
            .map(|(u, e)| {
                equipo += e;
                (u, nombres.get(&u).cloned().unwrap_or_default(), e)
            })
            .collect();
        personas.sort_by_cached_key(|(u, nombre, _)| (normalizar(nombre), *u));
        Ok(EfectividadReal {
            hoy,
            periodo,
            personas,
            sin_marcar,
            equipo,
        })
    }
}
