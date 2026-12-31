//! LOG-01 a LOG-10 · La logística (fase 13): un nivel del árbol a la vez (con sus filtros, el rango de una cifra y la
//! comparación con un mes anterior), las opciones de los filtros, el detalle de un producto y el Excel con el árbol
//! completo. Las reglas están en `dominio/logistica.rs`. Pide `ver_pedidos`; el dinero, además `ver_valores`; el Excel,
//! `exportar`. Todo en la tienda y la moneda de trabajo.

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::Date;
use nucleo::{ErrorDeCampo, ErrorPersistencia};
use plataforma::libro::{self, Celda, Hoja as HojaDeLibro};

use super::{Archivo, CasosDeUso, ErrorReportes, periodo_del_tablero};
use crate::api::Tienda;
use crate::dominio::Periodo;
use crate::dominio::logistica::{
    Columna, Dimension, Fila, Filtros, Hoja, Medidas, Nivel, Opciones, Pedido, Rango, ValorDeColumna, arbol,
    monedas, nivel, opciones, periodo_comparado,
};

/// Lo que se pide de la logística.
#[derive(Debug, Clone, Default)]
pub(crate) struct ConsultaDeLogistica {
    pub(crate) desde: Option<Date>,
    pub(crate) hasta: Option<Date>,
    /// La moneda de trabajo (sin ella: la primera de las del periodo).
    pub(crate) moneda: Option<String>,
    pub(crate) filtros: Filtros,
    pub(crate) rango: Option<Rango>,
    /// LOG-05 · El año y el mes con que se compara.
    pub(crate) comparar: Option<(i16, i8)>,
}

/// LOG-05 · Una tienda a la que le faltan pedidos de un periodo: solo están todos los creados desde ese día (los de antes
/// no se trajeron de Dropi). Sin avisarlo, el periodo parece haber vendido menos de lo que vendió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TiendaIncompleta {
    pub(crate) nombre: String,
    pub(crate) completa_desde: Date,
}

/// Las tiendas a las que les faltan pedidos del periodo.
fn incompletas(tiendas: &[Tienda], periodo: Periodo) -> Vec<TiendaIncompleta> {
    tiendas
        .iter()
        .filter_map(|t| {
            let completa_desde = t.completa_desde.filter(|d| *d > periodo.desde)?;
            Some(TiendaIncompleta {
                nombre: t.nombre.clone(),
                completa_desde,
            })
        })
        .collect()
}

/// Las hojas de un periodo en la moneda de trabajo, y las del periodo comparado.
#[derive(Debug, Clone)]
struct Datos {
    hoy: Date,
    periodo: Periodo,
    comparado: Option<Periodo>,
    monedas: Vec<String>,
    moneda: Option<String>,
    hojas: Vec<Hoja>,
    antes: Option<Vec<Hoja>>,
    incompletas: Vec<TiendaIncompleta>,
    incompletas_antes: Vec<TiendaIncompleta>,
    valores: bool,
}

/// Lo que se responde de un nivel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NivelDeLogistica {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    pub(crate) comparado: Option<Periodo>,
    /// Las monedas del periodo y la de trabajo.
    pub(crate) monedas: Vec<String>,
    pub(crate) moneda: Option<String>,
    pub(crate) nivel: Nivel,
    /// LOG-05 · Las tiendas de trabajo, de esa moneda, a las que les faltan pedidos del periodo, y del comparado.
    pub(crate) incompletas: Vec<TiendaIncompleta>,
    pub(crate) incompletas_antes: Vec<TiendaIncompleta>,
    /// Quien pregunta ve el dinero.
    pub(crate) valores: bool,
}

/// LOG-06 · Lo que se puede elegir en los filtros, con el periodo y las monedas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpcionesDeLogistica {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    pub(crate) monedas: Vec<String>,
    pub(crate) moneda: Option<String>,
    pub(crate) opciones: Opciones,
}

/// LOG-08 · El detalle de un producto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DetalleDeProducto {
    pub(crate) periodo: Periodo,
    pub(crate) moneda: Option<String>,
    pub(crate) nombre: String,
    pub(crate) proveedor: Option<String>,
    pub(crate) total: Medidas,
    pub(crate) por_transportadora: Vec<Fila>,
    pub(crate) valores: bool,
}

fn campo(campo: &str, mensaje: &str) -> ErrorReportes {
    ErrorReportes::Datos(vec![ErrorDeCampo::nuevo(campo, mensaje)])
}

impl<C: Send> CasosDeUso<C> {
    /// Las hojas del periodo (y del comparado) en la moneda de trabajo, con los permisos ya revisados.
    async fn datos_de_logistica(
        &self,
        actor: &ActorDeEmpresa,
        consulta: &ConsultaDeLogistica,
    ) -> Result<Datos, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let hoy = self.momento(&mut c, empresa).await?.1.date();
        let periodo = periodo_del_tablero(consulta.desde, consulta.hasta, hoy)?;
        let comparado = consulta
            .comparar
            .map(|(ano, mes)| {
                periodo_comparado(periodo, ano, mes)
                    .map_err(|_| campo("comparar", "Elige un mes anterior al del periodo."))
            })
            .transpose()?;
        let ahora = self.reloj.ahora();
        let tienda = actor.tienda();
        let todas = self
            .repositorio
            .logistica(&mut c, empresa, periodo, tienda, ahora)
            .await?;
        let antes = match comparado {
            Some(p) => Some(
                self.repositorio
                    .logistica(&mut c, empresa, p, tienda, ahora)
                    .await?,
            ),
            None => None,
        };
        let mut tiendas = self.tiendas_de_trabajo(&mut c, actor).await?;
        self.transacciones.confirmar(c).await?;
        let monedas = monedas(&todas);
        let moneda = match &consulta.moneda {
            Some(m) if monedas.contains(m) => Some(m.clone()),
            Some(m) if monedas.is_empty() => Some(m.clone()),
            Some(_) => return Err(campo("moneda", "No hay pedidos en esa moneda en el periodo.")),
            None => monedas.first().cloned(),
        };
        if let Some(m) = &moneda {
            tiendas.retain(|t| t.moneda == *m);
        }
        let de_la_moneda = |hojas: Vec<Hoja>| -> Vec<Hoja> {
            hojas
                .into_iter()
                .filter(|h| moneda.as_deref().is_some_and(|m| h.moneda == m))
                .collect()
        };
        Ok(Datos {
            hoy,
            periodo,
            comparado,
            hojas: de_la_moneda(todas),
            antes: antes.map(de_la_moneda),
            incompletas: incompletas(&tiendas, periodo),
            incompletas_antes: comparado.map_or_else(Vec::new, |p| incompletas(&tiendas, p)),
            monedas,
            moneda,
            valores: actor.puede(Permiso::VerValores),
        })
    }

    /// LOG-01 a LOG-05 y LOG-10 · Un nivel de la vista: el que sigue a la ruta (vacía: el primero).
    pub(crate) async fn logistica(
        &self,
        actor: &ActorDeEmpresa,
        consulta: &ConsultaDeLogistica,
        vista: Dimension,
        ruta: &[String],
    ) -> Result<NivelDeLogistica, ErrorReportes> {
        let d = self.datos_de_logistica(actor, consulta).await?;
        let pedido = Pedido {
            ruta,
            filtros: consulta.filtros.clone(),
            rango: consulta.rango,
        };
        let nivel = nivel(&d.hojas, d.antes.as_deref(), vista, &pedido)
            .map_err(|_| campo("ruta", "La ruta tiene más niveles de los que tiene la vista."))?;
        Ok(NivelDeLogistica {
            hoy: d.hoy,
            periodo: d.periodo,
            comparado: d.comparado,
            monedas: d.monedas,
            moneda: d.moneda,
            nivel,
            incompletas: d.incompletas,
            incompletas_antes: d.incompletas_antes,
            valores: d.valores,
        })
    }

    /// LOG-06 · Lo que se puede elegir en los filtros del periodo, en la moneda de trabajo.
    pub(crate) async fn opciones_de_logistica(
        &self,
        actor: &ActorDeEmpresa,
        consulta: &ConsultaDeLogistica,
    ) -> Result<OpcionesDeLogistica, ErrorReportes> {
        let d = self.datos_de_logistica(actor, consulta).await?;
        Ok(OpcionesDeLogistica {
            opciones: opciones(&d.hojas),
            hoy: d.hoy,
            periodo: d.periodo,
            monedas: d.monedas,
            moneda: d.moneda,
        })
    }

    /// LOG-08 · El detalle de un producto (por su clave): su proveedor, cómo le fue y por transportadora.
    pub(crate) async fn producto_de_logistica(
        &self,
        actor: &ActorDeEmpresa,
        consulta: &ConsultaDeLogistica,
        clave: &str,
    ) -> Result<DetalleDeProducto, ErrorReportes> {
        let d = self.datos_de_logistica(actor, consulta).await?;
        let pedido = Pedido {
            filtros: Filtros {
                productos: vec![clave.to_owned()],
                ..Filtros::default()
            },
            ..Pedido::default()
        };
        let por_transportadora = nivel(&d.hojas, None, Dimension::Transportadora, &pedido)
            .map_err(|_| ErrorPersistencia::Otro("nivel de transportadoras".into()))?;
        let nombre = d
            .hojas
            .iter()
            .map(|h| h.valor(Dimension::Producto))
            .find(|v| v.clave == clave)
            .map(|v| v.nombre)
            .ok_or(ErrorReportes::ProductoNoEncontrado)?;
        let proveedor = match clave.parse::<i64>() {
            Ok(id) => {
                let mut c = self.transacciones.iniciar(actor.alcance()).await?;
                let proveedor = self
                    .repositorio
                    .proveedor(&mut c, actor.empresa, id, d.hoy)
                    .await?;
                self.transacciones.confirmar(c).await?;
                proveedor
            }
            Err(_) => None,
        };
        Ok(DetalleDeProducto {
            periodo: d.periodo,
            moneda: d.moneda,
            nombre,
            proveedor,
            total: por_transportadora.total,
            por_transportadora: por_transportadora.filas,
            valores: d.valores,
        })
    }

    /// LOG-09 · El Excel de la vista: el árbol completo con sus filtros y el rango, con las columnas que se ven (las de
    /// dinero, solo con `ver_valores`) y, si se compara, las del mes comparado. Si a una tienda le faltan pedidos de alguno
    /// de los dos, lo dice debajo del total. Pide `exportar`.
    pub(crate) async fn exportar_logistica(
        &self,
        actor: &ActorDeEmpresa,
        consulta: &ConsultaDeLogistica,
        vista: Dimension,
        columnas: &[Columna],
    ) -> Result<Archivo, ErrorReportes> {
        Self::exigir(actor, Permiso::Exportar)?;
        let d = self.datos_de_logistica(actor, consulta).await?;
        // En el orden de la tabla, sin repetir; las de dinero, solo con `ver_valores`.
        let columnas: Vec<Columna> = Columna::TODAS
            .into_iter()
            .filter(|c| columnas.contains(c) && (d.valores || !c.es_dinero()))
            .collect();
        let pedido = Pedido {
            ruta: &[],
            filtros: consulta.filtros.clone(),
            rango: consulta.rango,
        };
        let total = nivel(&d.hojas, d.antes.as_deref(), vista, &pedido)
            .map_err(|_| ErrorPersistencia::Otro("primer nivel".into()))?;
        let filas = arbol(&d.hojas, d.antes.as_deref(), vista, &pedido);
        let moneda = d.moneda.clone().unwrap_or_default();
        let comparando = d.antes.is_some();
        let mut encabezados: Vec<String> = vec!["Nivel".into(), "Tipo".into(), "Nombre".into()];
        for c in &columnas {
            encabezados.push(c.titulo().to_owned());
            if comparando {
                encabezados.push(format!("{} (mes comparado)", c.titulo()));
            }
        }
        // El total de cada nivel (para el % del total): el de la fila de arriba, o el general.
        let mut de_arriba: Vec<(Medidas, Option<Medidas>)> = vec![(total.total, total.total_antes)];
        let mut celdas = Vec::with_capacity(filas.len() + 1);
        for f in &filas {
            de_arriba.truncate(f.nivel + 1);
            let (del_total, del_total_antes) = de_arriba[f.nivel];
            let nombre = match &f.fila.valor.detalle {
                Some(departamento) => format!("{} ({departamento})", f.fila.valor.nombre),
                None => f.fila.valor.nombre.clone(),
            };
            let mut fila = vec![
                Celda::Entero(i64::try_from(f.nivel + 1).unwrap_or(0)),
                Celda::texto(nombre_de_dimension(f.dimension)),
                Celda::texto(format!("{}{nombre}", "  ".repeat(f.nivel))),
            ];
            for c in &columnas {
                fila.push(celda(c.valor(&f.fila.medidas, &del_total), &moneda));
                if comparando {
                    let antes = f.fila.antes.unwrap_or_default();
                    fila.push(celda(
                        c.valor(&antes, &del_total_antes.unwrap_or_default()),
                        &moneda,
                    ));
                }
            }
            celdas.push(fila);
            de_arriba.push((f.fila.medidas, f.fila.antes));
        }
        let mut pie = vec![Celda::Vacia, Celda::Vacia, Celda::texto("Total")];
        for c in &columnas {
            pie.push(celda(c.valor(&total.total, &total.total), &moneda));
            if comparando {
                let antes = total.total_antes.unwrap_or_default();
                pie.push(celda(c.valor(&antes, &antes), &moneda));
            }
        }
        celdas.push(pie);
        let del_comparado = d
            .comparado
            .into_iter()
            .flat_map(|p| d.incompletas_antes.iter().map(move |t| (p, t)));
        for (p, t) in d.incompletas.iter().map(|t| (d.periodo, t)).chain(del_comparado) {
            let aviso = format!(
                "Faltan pedidos del {} al {}: los de {} están completos desde el {}.",
                p.desde, p.hasta, t.nombre, t.completa_desde
            );
            celdas.push(vec![Celda::Vacia, Celda::Vacia, Celda::texto(aviso)]);
        }
        let contenido = libro::xlsx(&[HojaDeLibro {
            nombre: "Logística",
            encabezados: encabezados.iter().map(String::as_str).collect(),
            filas: celdas,
        }])
        .map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
        Ok(Archivo {
            nombre: format!("logistica_{}_{}.xlsx", d.periodo.desde, d.periodo.hasta),
            contenido,
        })
    }
}

const fn nombre_de_dimension(d: Dimension) -> &'static str {
    match d {
        Dimension::Producto => "Producto",
        Dimension::Transportadora => "Transportadora",
        Dimension::Departamento => "Departamento",
        Dimension::Ciudad => "Ciudad",
    }
}

/// La celda de un valor: los porcentajes y los días con un decimal; el dinero en la unidad mayor de la moneda.
fn celda(v: ValorDeColumna, moneda: &str) -> Celda {
    let un_decimal = |x: f64| (x * 10.0).round() / 10.0;
    match v {
        ValorDeColumna::Pedidos(n) => Celda::Entero(i64::from(n)),
        ValorDeColumna::Porcentaje(p) | ValorDeColumna::Dias(p) => {
            p.map_or(Celda::Vacia, |x| Celda::Decimal(un_decimal(x)))
        }
        ValorDeColumna::Dinero(d) => d.map_or(Celda::Vacia, |x| {
            Celda::Decimal(nucleo::moneda::en_unidad_mayor(x, moneda))
        }),
    }
}
