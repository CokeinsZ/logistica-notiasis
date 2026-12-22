//! Los reportes con SQLx, sobre las vistas publicadas de `pedidos` y `gestion` (sin datos personales), siempre con la
//! RLS de la empresa y el filtro explícito por `empresa_id`. A lo de las vistas se suman los totales de los pedidos
//! que ya se borraron (`reportes.*_borrados`, retención de 3 meses): los días borrados dan los mismos números.
//!
//! Con una tienda (`tienda`: una fuente de `pedidos`), solo lo de sus pedidos: los de `v_pedido` por su `fuente_id`;
//! las gestiones y las atribuciones, por la fuente de su pedido en `pedidos.v_fuente_del_pedido` (también los
//! retirados); lo borrado, por su `fuente_id` (lo guardado antes del 17/12/2026 no tiene: solo cuenta sin tienda).

use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{
    Agregados, Ciudad, ClienteDuplicado, ConfirmadosDe, Duplicados, EstadoContado, FilaDeResultados,
    PedidoDuplicado, RepositorioReportes, SinMarcar, ValorPorMoneda,
};
use crate::dominio::cancelaciones::{FilaDeCancelados, ProductoDelOrigen, ValorDeMotivo};
use crate::dominio::dinero::{PedidosDeMoneda, Sumas};
use crate::dominio::novedades::ConteosDeNovedades;
use crate::dominio::rendimiento::{Cruce, TiempoDeEntrega};
use crate::dominio::rentabilidad::FilaDeRentabilidad;
use crate::dominio::{Periodo, PorGrupo, Resultado};
use crate::infraestructura::dinero::{POR_DIA_DE_PRODUCTO, partes_de_producto};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ReportesPg;

fn contar(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

fn sumar(grupos: &mut PorGrupo, grupo: &str, n: i64) -> Result<(), ErrorPersistencia> {
    if grupos.sumar(grupo, contar(n)) {
        Ok(())
    } else {
        Err(corrupto(grupo))
    }
}

/// Una fila de los conteos del periodo: el conjunto al que pertenece (`total`, `dia`, `transportadora`, `ciudad`,
/// `estado` o `moneda`), su clave y el grupo.
#[derive(sqlx::FromRow)]
struct FilaAgregada {
    conjunto: String,
    fecha: Option<jiff_sqlx::Date>,
    transportadora: Option<String>,
    departamento: Option<String>,
    ciudad: Option<String>,
    municipio_id: Option<i32>,
    estado: Option<String>,
    moneda: Option<String>,
    grupo: String,
    pedidos: i64,
    valor: Option<i64>,
}

/// ENV-10 · Los grupos de los pedidos que la transportadora ya recogió.
pub(crate) const DESPACHADOS: &str =
    "('en_camino', 'en_oficina', 'novedad', 'entregado', 'devolucion', 'indemnizado_perdido')";

#[derive(sqlx::FromRow)]
struct FilaCruce {
    ciudad: String,
    departamento: String,
    municipio_id: Option<i32>,
    transportadora: String,
    grupo: String,
    pedidos: i64,
}

#[derive(sqlx::FromRow)]
struct FilaTiempo {
    ciudad: String,
    departamento: String,
    transportadora: String,
    mediana: f64,
    pedidos: i64,
}

/// Ordena de más a menos pedidos; entre iguales, por nombre (el sistema anterior los dejaba en el orden en que
/// aparecían).
/// DIN-04, DIN-05 y CAL-05 · Los pedidos de una moneda y un grupo, con sus sumas de dinero.
#[derive(sqlx::FromRow)]
struct FilaDeMoneda {
    moneda: String,
    grupo: String,
    pedidos: i64,
    valor: i64,
    flete: i64,
    con_flete: i64,
    costo: i64,
    con_costo: i64,
    ganancia: i64,
    con_ganancia: i64,
    exactas: i64,
}

impl FilaDeMoneda {
    fn sumas(&self) -> Sumas {
        Sumas {
            pedidos: contar(self.pedidos),
            valor: self.valor,
            flete: self.flete,
            con_flete: contar(self.con_flete),
            costo: self.costo,
            con_costo: contar(self.con_costo),
            ganancia: self.ganancia,
            con_ganancia: contar(self.con_ganancia),
            exactas: contar(self.exactas),
        }
    }
}

/// DIN-07 · Los pedidos de un producto en una moneda y un grupo, con su parte del dinero.
#[derive(sqlx::FromRow)]
struct FilaDeProducto {
    producto_id_externo: Option<i64>,
    nombre_producto: String,
    moneda: String,
    grupo: String,
    pedidos: i64,
    valor: i64,
    flete: i64,
    con_flete: i64,
    costo: i64,
    con_costo: i64,
    ganancia: i64,
    con_ganancia: i64,
    exactas: i64,
}

impl FilaDeProducto {
    fn sumas(&self) -> Sumas {
        Sumas {
            pedidos: contar(self.pedidos),
            valor: self.valor,
            flete: self.flete,
            con_flete: contar(self.con_flete),
            costo: self.costo,
            con_costo: contar(self.con_costo),
            ganancia: self.ganancia,
            con_ganancia: contar(self.con_ganancia),
            exactas: contar(self.exactas),
        }
    }
}

fn de_mas_a_menos<T>(filas: &mut [T], total: impl Fn(&T) -> u32, nombre: impl Fn(&T) -> String) {
    filas.sort_by(|a, b| total(b).cmp(&total(a)).then_with(|| nombre(a).cmp(&nombre(b))));
}

#[async_trait]
impl RepositorioReportes<UnidadDeTrabajo> for ReportesPg {
    async fn por_grupo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
        tienda: Option<i64>,
    ) -> Result<PorGrupo, ErrorPersistencia> {
        let filas: Vec<(String, i64)> = sqlx::query_as(
            "SELECT grupo, sum(n)::bigint FROM ( \
               SELECT grupo::text AS grupo, count(*) AS n FROM pedidos.v_pedido \
               WHERE empresa_id = $1 AND ($2::date IS NULL OR fecha_creacion >= $2) \
                 AND ($3::date IS NULL OR fecha_creacion <= $3) AND ($4::bigint IS NULL OR fuente_id = $4) \
               GROUP BY grupo \
               UNION ALL \
               SELECT grupo::text, sum(pedidos) FROM reportes.pedidos_borrados \
               WHERE empresa_id = $1 AND ($2::date IS NULL OR fecha >= $2) AND ($3::date IS NULL OR fecha <= $3) \
                 AND ($4::bigint IS NULL OR fuente_id = $4) \
               GROUP BY grupo \
             ) t GROUP BY grupo",
        )
        .bind(empresa.valor())
        .bind(desde.map(ToSqlx::to_sqlx))
        .bind(hasta.map(ToSqlx::to_sqlx))
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut grupos = PorGrupo::default();
        for (grupo, n) in filas {
            sumar(&mut grupos, &grupo, n)?;
        }
        Ok(grupos)
    }

    async fn agregados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Agregados, ErrorPersistencia> {
        // Una sola lectura de los pedidos del periodo para todas las tablas. GROUPING dice a qué conjunto
        // pertenece cada fila (un bit por columna que no agrupa).
        let filas: Vec<FilaAgregada> = sqlx::query_as(
            "SELECT CASE GROUPING(fecha_creacion, transportadora, departamento, ciudad, estado, moneda) \
                        WHEN 63 THEN 'total' WHEN 31 THEN 'dia' WHEN 47 THEN 'transportadora' \
                        WHEN 51 THEN 'ciudad' WHEN 61 THEN 'estado' ELSE 'moneda' END AS conjunto, \
                    fecha_creacion AS fecha, transportadora, departamento, ciudad, max(municipio_id) AS municipio_id, \
                    estado, moneda, grupo::text AS grupo, sum(pedidos)::bigint AS pedidos, sum(total)::bigint AS valor \
             FROM ( \
               SELECT fecha_creacion, coalesce(nullif(transportadora, ''), 'Sin transportadora') AS transportadora, \
                      departamento, ciudad, municipio_id, estado, moneda, grupo, 1 AS pedidos, total::bigint AS total \
               FROM pedidos.v_pedido \
               WHERE empresa_id = $1 AND fecha_creacion BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
               UNION ALL \
               SELECT fecha, coalesce(nullif(transportadora, ''), 'Sin transportadora'), \
                      departamento, ciudad, municipio_id, estado, moneda, grupo, pedidos, total \
               FROM reportes.pedidos_borrados \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
             ) p \
             GROUP BY GROUPING SETS ((grupo), (fecha_creacion, grupo), (transportadora, grupo), \
                                     (departamento, ciudad, grupo), (estado, grupo), (moneda, grupo))",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;

        let mut a = Agregados::default();
        let mut dias: HashMap<Date, PorGrupo> = HashMap::new();
        let mut transportadoras: HashMap<String, PorGrupo> = HashMap::new();
        let mut ciudades: HashMap<(String, String), (Option<i32>, PorGrupo)> = HashMap::new();
        // El estado con sus pedidos por grupo (si se cambió la clasificación, un estado puede tener dos).
        let mut estados: HashMap<String, HashMap<String, u32>> = HashMap::new();
        for f in filas {
            let grupo = f.grupo.as_str();
            match f.conjunto.as_str() {
                "total" => sumar(&mut a.total, grupo, f.pedidos)?,
                "dia" => {
                    let fecha = f.fecha.ok_or_else(|| corrupto("día"))?.to_jiff();
                    sumar(dias.entry(fecha).or_default(), grupo, f.pedidos)?;
                }
                "transportadora" => sumar(
                    transportadoras
                        .entry(f.transportadora.unwrap_or_default())
                        .or_default(),
                    grupo,
                    f.pedidos,
                )?,
                "ciudad" => {
                    let clave = (f.ciudad.unwrap_or_default(), f.departamento.unwrap_or_default());
                    let (municipio, grupos) = ciudades.entry(clave).or_default();
                    *municipio = (*municipio).max(f.municipio_id);
                    sumar(grupos, grupo, f.pedidos)?;
                }
                "estado" => {
                    *estados
                        .entry(f.estado.unwrap_or_default())
                        .or_default()
                        .entry(f.grupo.clone())
                        .or_default() += contar(f.pedidos);
                }
                _ => {
                    if grupo == "entregado" {
                        a.valor_entregado.push(ValorPorMoneda {
                            moneda: f.moneda.unwrap_or_default(),
                            total: f.valor.unwrap_or(0),
                        });
                    }
                }
            }
        }
        a.valor_entregado.sort_by(|x, y| x.moneda.cmp(&y.moneda));
        a.dias = dias.into_iter().collect();
        a.dias.sort_by_key(|(fecha, _)| *fecha);
        a.transportadoras = transportadoras.into_iter().collect();
        de_mas_a_menos(&mut a.transportadoras, |(_, g)| g.total(), |(n, _)| n.clone());
        a.ciudades = ciudades
            .into_iter()
            .map(|((ciudad, departamento), (municipio_id, grupos))| Ciudad {
                ciudad,
                departamento,
                municipio_id,
                grupos,
            })
            .collect();
        de_mas_a_menos(
            &mut a.ciudades,
            |c| c.grupos.total(),
            |c| format!("{}|{}", c.ciudad, c.departamento),
        );
        a.estados = estados
            .into_iter()
            .map(|(estado, grupos)| {
                let pedidos = grupos.values().sum();
                // El grupo con más pedidos de ese estado (para su color).
                let grupo = grupos
                    .into_iter()
                    .max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(&x.0)))
                    .map(|(g, _)| g)
                    .unwrap_or_default();
                EstadoContado {
                    estado,
                    grupo,
                    pedidos,
                }
            })
            .collect();
        de_mas_a_menos(&mut a.estados, |e| e.pedidos, |e| e.estado.clone());
        Ok(a)
    }

    async fn confirmados_por_persona(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<ConfirmadosDe>, ErrorPersistencia> {
        // La última salida confirmada de cada pedido que salió confirmado en el periodo: si esa última cae fuera,
        // el pedido cuenta en otro periodo. La vista de pedidos no trae los retirados.
        let filas: Vec<(Option<i64>, String, i64)> = sqlx::query_as(
            "WITH del_periodo AS ( \
               SELECT DISTINCT pedido_id FROM gestion.v_atribucion \
               WHERE empresa_id = $1 AND resultado = 'confirmado' AND fecha_operacion BETWEEN $2 AND $3), \
             ultima AS ( \
               SELECT DISTINCT ON (a.pedido_id) a.pedido_id, a.usuario_id, a.fecha_operacion \
               FROM gestion.v_atribucion a JOIN del_periodo d ON d.pedido_id = a.pedido_id \
               WHERE a.empresa_id = $1 AND a.resultado = 'confirmado' \
               ORDER BY a.pedido_id, a.ocurrido_en DESC, a.historial_estado_id DESC) \
             SELECT usuario_id, grupo, sum(pedidos)::bigint FROM ( \
               SELECT u.usuario_id, p.grupo::text AS grupo, count(*) AS pedidos \
               FROM ultima u JOIN pedidos.v_pedido p ON p.empresa_id = $1 AND p.id = u.pedido_id \
               WHERE u.fecha_operacion BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR p.fuente_id = $4) \
               GROUP BY 1, 2 \
               UNION ALL \
               SELECT usuario_id, grupo::text, sum(pedidos) FROM reportes.efectividad_borrada \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
               GROUP BY 1, 2 \
             ) t GROUP BY 1, 2 ORDER BY 1 NULLS LAST, 2",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut lista: Vec<ConfirmadosDe> = Vec::new();
        for (usuario, grupo, pedidos) in filas {
            let usuario = usuario.map(IdUsuario::nuevo);
            if lista.last().is_none_or(|f| f.usuario != usuario) {
                lista.push(ConfirmadosDe {
                    usuario,
                    grupos: PorGrupo::default(),
                });
            }
            if let Some(fila) = lista.last_mut() {
                sumar(&mut fila.grupos, &grupo, pedidos)?;
            }
        }
        Ok(lista)
    }

    async fn cruces(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<Cruce>, ErrorPersistencia> {
        // Como la tabla de ciudades: la ciudad y la transportadora como las escribe el origen, y lo borrado con
        // sus totales (que guardan las dos juntas).
        // `DESPACHADOS` es una constante: no lleva nada de afuera.
        let filas: Vec<FilaCruce> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT ciudad, departamento, max(municipio_id) AS municipio_id, transportadora, grupo::text AS grupo, \
                    sum(pedidos)::bigint AS pedidos \
             FROM ( \
               SELECT ciudad, departamento, municipio_id, \
                      coalesce(nullif(transportadora, ''), 'Sin transportadora') AS transportadora, grupo, 1 AS pedidos \
               FROM pedidos.v_pedido \
               WHERE empresa_id = $1 AND fecha_creacion BETWEEN $2 AND $3 AND grupo IN {DESPACHADOS} \
                 AND ($4::bigint IS NULL OR fuente_id = $4) \
               UNION ALL \
               SELECT ciudad, departamento, municipio_id, coalesce(nullif(transportadora, ''), 'Sin transportadora'), \
                      grupo, pedidos \
               FROM reportes.pedidos_borrados \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND grupo IN {DESPACHADOS} \
                 AND ($4::bigint IS NULL OR fuente_id = $4) \
             ) p \
             GROUP BY ciudad, departamento, transportadora, grupo"
        )))
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut cruces: BTreeMap<(String, String, String), (Option<i32>, PorGrupo)> = BTreeMap::new();
        for f in filas {
            let (municipio, grupos) = cruces
                .entry((f.ciudad, f.departamento, f.transportadora))
                .or_default();
            *municipio = (*municipio).max(f.municipio_id);
            sumar(grupos, &f.grupo, f.pedidos)?;
        }
        Ok(cruces
            .into_iter()
            .map(
                |((ciudad, departamento, transportadora), (municipio_id, grupos))| Cruce {
                    ciudad,
                    departamento,
                    municipio_id,
                    transportadora,
                    grupos,
                },
            )
            .collect())
    }

    async fn tiempos_de_entrega(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<TiempoDeEntrega>, ErrorPersistencia> {
        // Desde el primer cambio a en camino, en oficina o novedad hasta el primero a entregado (el historial
        // guarda los cambios de grupo con la hora en que ocurrieron).
        let filas: Vec<FilaTiempo> = sqlx::query_as(
            "SELECT p.ciudad, p.departamento, \
                    coalesce(nullif(p.transportadora, ''), 'Sin transportadora') AS transportadora, \
                    percentile_cont(0.5) WITHIN GROUP \
                      (ORDER BY (extract(epoch FROM t.llego - t.salio) / 86400)::float8) AS mediana, \
                    count(*) AS pedidos \
             FROM pedidos.v_pedido p \
             CROSS JOIN LATERAL ( \
               SELECT min(h.ocurrido_en) FILTER (WHERE h.grupo IN ('en_camino', 'en_oficina', 'novedad')) AS salio, \
                      min(h.ocurrido_en) FILTER (WHERE h.grupo = 'entregado') AS llego \
               FROM pedidos.v_historial_estado h \
               WHERE h.empresa_id = p.empresa_id AND h.pedido_id = p.id \
             ) t \
             WHERE p.empresa_id = $1 AND p.fecha_creacion BETWEEN $2 AND $3 AND p.grupo = 'entregado' \
               AND t.llego >= t.salio AND ($4::bigint IS NULL OR p.fuente_id = $4) \
             GROUP BY 1, 2, 3",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| TiempoDeEntrega {
                ciudad: f.ciudad,
                departamento: f.departamento,
                transportadora: f.transportadora,
                mediana_dias: f.mediana,
                pedidos: contar(f.pedidos),
            })
            .collect())
    }

    async fn por_moneda(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
        tienda: Option<i64>,
    ) -> Result<Vec<PedidosDeMoneda>, ErrorPersistencia> {
        // El dinero de cada pedido sale de `pedidos.v_dinero` (el costo, si todas sus líneas lo tienen; la ganancia
        // exacta o la estimada). Lo borrado antes del 18/12/2026 no guardó el flete (NULL) y lo de antes de la fase 11,
        // ni el costo ni la ganancia: esas filas cuentan en los conteos y en el valor, no en lo demás.
        let filas: Vec<FilaDeMoneda> = sqlx::query_as(
            "SELECT moneda, grupo, sum(pedidos)::bigint AS pedidos, coalesce(sum(total), 0)::bigint AS valor, \
                    coalesce(sum(flete), 0)::bigint AS flete, coalesce(sum(con_flete), 0)::bigint AS con_flete, \
                    coalesce(sum(costo), 0)::bigint AS costo, coalesce(sum(con_costo), 0)::bigint AS con_costo, \
                    coalesce(sum(ganancia), 0)::bigint AS ganancia, \
                    coalesce(sum(con_ganancia), 0)::bigint AS con_ganancia, \
                    coalesce(sum(exactas), 0)::bigint AS exactas \
             FROM ( \
               SELECT p.moneda, p.grupo::text AS grupo, 1 AS pedidos, p.total::bigint AS total, \
                      p.flete::bigint AS flete, 1 AS con_flete, d.costo, (d.costo IS NOT NULL)::int AS con_costo, \
                      d.ganancia, (d.ganancia IS NOT NULL)::int AS con_ganancia, d.exacta::int AS exactas \
               FROM pedidos.v_pedido p \
               JOIN pedidos.v_dinero d ON d.empresa_id = p.empresa_id AND d.pedido_id = p.id \
               WHERE p.empresa_id = $1 AND ($2::date IS NULL OR p.fecha_creacion >= $2) \
                 AND ($3::date IS NULL OR p.fecha_creacion <= $3) AND ($4::bigint IS NULL OR p.fuente_id = $4) \
               UNION ALL \
               SELECT moneda, grupo::text, pedidos, total, flete, CASE WHEN flete IS NULL THEN 0 ELSE pedidos END, \
                      costo, coalesce(con_costo, 0), ganancia, coalesce(con_ganancia, 0), coalesce(exactas, 0) \
               FROM reportes.pedidos_borrados \
               WHERE empresa_id = $1 AND ($2::date IS NULL OR fecha >= $2) AND ($3::date IS NULL OR fecha <= $3) \
                 AND ($4::bigint IS NULL OR fuente_id = $4) \
             ) p \
             GROUP BY moneda, grupo \
             ORDER BY moneda, grupo",
        )
        .bind(empresa.valor())
        .bind(desde.map(ToSqlx::to_sqlx))
        .bind(hasta.map(ToSqlx::to_sqlx))
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut monedas: Vec<PedidosDeMoneda> = Vec::new();
        for f in filas {
            if monedas.last().is_none_or(|m| m.moneda != f.moneda) {
                monedas.push(PedidosDeMoneda {
                    moneda: f.moneda.clone(),
                    ..PedidosDeMoneda::default()
                });
            }
            let Some(m) = monedas.last_mut() else {
                continue;
            };
            m.grupos.insert(f.grupo.clone(), f.sumas());
        }
        Ok(monedas)
    }

    async fn valor_de_cancelados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<ValorDeMotivo>, ErrorPersistencia> {
        // Los mismos cancelados de `cancelados` (el resultado que gana en cada pedido y día para el equipo), con el
        // total y la moneda de su pedido: los retirados no tienen valor.
        let filas: Vec<(Option<String>, String, i64)> = sqlx::query_as(
            "WITH g AS ( \
               SELECT id, pedido_id, fecha_operacion, registrada_en, resultado, motivo_id, \
                      CASE resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
               FROM gestion.v_gestion \
               WHERE empresa_id = $1 AND proceso = 'confirmacion' AND fecha_operacion BETWEEN $2 AND $3 \
                 AND ($4::bigint IS NULL OR EXISTS (SELECT 1 FROM pedidos.v_fuente_del_pedido f \
                      WHERE f.empresa_id = $1 AND f.id = v_gestion.pedido_id AND f.fuente_id = $4))), \
             equipo AS ( \
               SELECT DISTINCT ON (fecha_operacion, pedido_id) fecha_operacion, pedido_id, resultado, motivo_id \
               FROM g ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC) \
             SELECT motivo, moneda, sum(valor)::bigint FROM ( \
               SELECT m.nombre AS motivo, p.moneda, sum(p.total) AS valor \
               FROM equipo e \
               JOIN pedidos.v_pedido p ON p.empresa_id = $1 AND p.id = e.pedido_id \
               LEFT JOIN gestion.v_motivo m ON m.empresa_id = $1 AND m.id = e.motivo_id \
               WHERE e.resultado = 'cancelado' \
               GROUP BY m.nombre, p.moneda \
               UNION ALL \
               SELECT motivo, moneda, sum(valor) FROM reportes.cancelaciones_borradas \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
                 AND moneda IS NOT NULL AND valor IS NOT NULL \
               GROUP BY motivo, moneda \
             ) t GROUP BY motivo, moneda ORDER BY motivo, moneda",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|(motivo, moneda, valor)| ValorDeMotivo {
                motivo,
                moneda,
                valor,
            })
            .collect())
    }

    async fn rentabilidad(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeRentabilidad>, ErrorPersistencia> {
        // Cada línea se lleva su parte del dinero de su pedido: según su costo si todas las líneas lo tienen; si no,
        // según sus unidades. Lo borrado sin moneda (antes de la fase 11) no entra.
        let partes = partes_de_producto("l.empresa_id = $1 AND l.fecha_creacion BETWEEN $2 AND $3");
        let filas: Vec<FilaDeProducto> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH {partes}, por_dia AS ({POR_DIA_DE_PRODUCTO}) \
             SELECT producto_id_externo, nombre_producto, moneda, grupo, sum(pedidos)::bigint AS pedidos, \
                    coalesce(sum(valor), 0)::bigint AS valor, coalesce(sum(flete), 0)::bigint AS flete, \
                    coalesce(sum(con_flete), 0)::bigint AS con_flete, coalesce(sum(costo), 0)::bigint AS costo, \
                    coalesce(sum(con_costo), 0)::bigint AS con_costo, \
                    coalesce(sum(ganancia), 0)::bigint AS ganancia, \
                    coalesce(sum(con_ganancia), 0)::bigint AS con_ganancia, \
                    coalesce(sum(exactas), 0)::bigint AS exactas \
             FROM ( \
               SELECT producto_id_externo, nombre_producto, moneda, grupo, pedidos, valor, flete, pedidos AS con_flete, \
                      costo, con_costo, ganancia, con_ganancia, exactas \
               FROM por_dia \
               WHERE ($4::bigint IS NULL OR fuente_id = $4) \
               UNION ALL \
               SELECT producto_id_externo, nombre_producto, moneda, grupo::text, pedidos, valor, flete, \
                      CASE WHEN flete IS NULL THEN 0 ELSE pedidos END, costo, con_costo, ganancia, con_ganancia, \
                      exactas \
               FROM reportes.productos_borrados \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
                 AND moneda IS NOT NULL \
             ) t \
             GROUP BY 1, 2, 3, 4 \
             ORDER BY 1, 2, 3, 4"
        )))
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| FilaDeRentabilidad {
                producto: ProductoDelOrigen {
                    id_externo: f.producto_id_externo,
                    nombre: f.nombre_producto.clone(),
                },
                moneda: f.moneda.clone(),
                grupo: f.grupo.clone(),
                sumas: f.sumas(),
            })
            .collect())
    }

    async fn duplicados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        limite: u32,
        tienda: Option<i64>,
    ) -> Result<Duplicados, ErrorPersistencia> {
        // El cliente es el que reconoció `clientes` por su celular; sin él no se puede comparar. Con una tienda, los
        // clientes con más de un pedido en ella.
        let (sin_telefono, pedidos, clientes): (i64, i64, i64) = sqlx::query_as(
            "WITH p AS ( \
               SELECT cliente_id FROM pedidos.v_pedido \
               WHERE empresa_id = $1 AND fecha_creacion BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4)), \
             d AS (SELECT count(*) AS n FROM p WHERE cliente_id IS NOT NULL GROUP BY cliente_id HAVING count(*) > 1) \
             SELECT (SELECT count(*) FROM p WHERE cliente_id IS NULL), \
                    (SELECT coalesce(sum(n - 1), 0)::bigint FROM d), (SELECT count(*) FROM d)",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;

        #[derive(sqlx::FromRow)]
        struct Fila {
            cliente_id: i64,
            id: i64,
            id_externo: i64,
            creado_en: jiff_sqlx::Timestamp,
            estado: String,
            grupo: String,
            productos: String,
            ciudad: String,
            departamento: String,
        }
        // Los de primer pedido más reciente primero; los pedidos de cada uno, del más viejo al más nuevo.
        let filas: Vec<Fila> = sqlx::query_as(
            "WITH p AS ( \
               SELECT id, id_externo, creado_en_origen, estado, grupo, resumen_productos, ciudad, departamento, \
                      cliente_id \
               FROM pedidos.v_pedido \
               WHERE empresa_id = $1 AND fecha_creacion BETWEEN $2 AND $3 AND cliente_id IS NOT NULL \
                 AND ($5::bigint IS NULL OR fuente_id = $5)), \
             d AS ( \
               SELECT cliente_id, min(creado_en_origen) AS primero FROM p \
               GROUP BY cliente_id HAVING count(*) > 1 \
               ORDER BY primero DESC, cliente_id DESC LIMIT $4) \
             SELECT p.cliente_id, p.id, p.id_externo, p.creado_en_origen AS creado_en, p.estado, \
                    p.grupo::text AS grupo, left(p.resumen_productos, 80) AS productos, p.ciudad, p.departamento \
             FROM d JOIN p USING (cliente_id) \
             ORDER BY d.primero DESC, d.cliente_id DESC, p.creado_en_origen, p.id",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(i64::from(limite))
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;

        let mut lista: Vec<ClienteDuplicado> = Vec::new();
        let mut actual: Option<i64> = None;
        for f in filas {
            let pedido = PedidoDuplicado {
                id: f.id,
                id_externo: f.id_externo,
                creado_en: f.creado_en.to_jiff(),
                estado: f.estado,
                grupo: f.grupo,
                productos: f.productos,
            };
            match lista.last_mut() {
                Some(cliente) if actual == Some(f.cliente_id) => cliente.pedidos.push(pedido),
                _ => {
                    actual = Some(f.cliente_id);
                    // La ciudad del primer pedido.
                    lista.push(ClienteDuplicado {
                        ciudad: f.ciudad,
                        departamento: f.departamento,
                        pedidos: vec![pedido],
                    });
                }
            }
        }
        Ok(Duplicados {
            pedidos: contar(pedidos),
            clientes: contar(clientes),
            sin_telefono: contar(sin_telefono),
            lista,
        })
    }

    async fn resultados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeResultados>, ErrorPersistencia> {
        // Como `gestion.v_resultado_diario` y `v_resultado_diario_equipo`, en una sola lectura.
        let filas: Vec<(jiff_sqlx::Date, Option<i64>, String, i32, i64)> = sqlx::query_as(
            "WITH g AS ( \
               SELECT id, pedido_id, usuario_id, fecha_operacion, hora_operacion, registrada_en, \
                      CASE resultado WHEN 'confirmado' THEN 'confirmado' WHEN 'cancelado' THEN 'cancelado' \
                           ELSE 'gestionado' END AS resultado, \
                      CASE resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
               FROM gestion.v_gestion \
               WHERE empresa_id = $1 AND proceso = 'confirmacion' AND fecha_operacion BETWEEN $2 AND $3 \
                 AND ($4::bigint IS NULL OR EXISTS (SELECT 1 FROM pedidos.v_fuente_del_pedido f \
                      WHERE f.empresa_id = $1 AND f.id = v_gestion.pedido_id AND f.fuente_id = $4))), \
             persona AS ( \
               SELECT DISTINCT ON (fecha_operacion, usuario_id, pedido_id) \
                      fecha_operacion, usuario_id, resultado, hora_operacion \
               FROM g ORDER BY fecha_operacion, usuario_id, pedido_id, prioridad DESC, registrada_en DESC, id DESC), \
             equipo AS ( \
               SELECT DISTINCT ON (fecha_operacion, pedido_id) \
                      fecha_operacion, NULL::bigint AS usuario_id, resultado, hora_operacion \
               FROM g ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC), \
             vivos AS ( \
               SELECT fecha_operacion AS fecha, usuario_id, resultado, \
                      CASE WHEN hora_operacion < '12:00' THEN 0 WHEN hora_operacion < '18:00' THEN 1 ELSE 2 END AS franja, \
                      count(*) AS pedidos \
               FROM (SELECT * FROM persona UNION ALL SELECT * FROM equipo) r \
               GROUP BY 1, 2, 3, 4) \
             SELECT fecha, usuario_id, resultado, franja, sum(pedidos)::bigint FROM ( \
               SELECT * FROM vivos \
               UNION ALL \
               SELECT fecha, usuario_id, resultado, franja::integer, pedidos \
               FROM reportes.resultados_borrados WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 \
                 AND ($4::bigint IS NULL OR fuente_id = $4) \
             ) t GROUP BY 1, 2, 3, 4",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|(fecha, usuario, resultado, franja, pedidos)| {
                Ok(FilaDeResultados {
                    fecha: fecha.to_jiff(),
                    usuario: usuario.map(IdUsuario::nuevo),
                    resultado: Resultado::desde_clave(&resultado).ok_or_else(|| corrupto(&resultado))?,
                    franja: usize::try_from(franja).map_err(|_| corrupto("franja"))?,
                    pedidos: contar(pedidos),
                })
            })
            .collect()
    }

    async fn sin_marcar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<(Date, SinMarcar)>, ErrorPersistencia> {
        let filas: Vec<(jiff_sqlx::Date, i64, i64)> = sqlx::query_as(
            "SELECT fecha, sum(confirmados)::bigint, sum(cancelados)::bigint FROM ( \
               SELECT fecha_operacion AS fecha, count(*) FILTER (WHERE resultado = 'confirmado') AS confirmados, \
                      count(*) FILTER (WHERE resultado = 'cancelado') AS cancelados \
               FROM gestion.v_atribucion \
               WHERE empresa_id = $1 AND usuario_id IS NULL AND fecha_operacion BETWEEN $2 AND $3 \
                 AND ($4::bigint IS NULL OR EXISTS (SELECT 1 FROM pedidos.v_fuente_del_pedido f \
                      WHERE f.empresa_id = $1 AND f.id = v_atribucion.pedido_id AND f.fuente_id = $4)) \
               GROUP BY fecha_operacion \
               UNION ALL \
               SELECT fecha, confirmados, cancelados FROM reportes.sin_marcar_borrados \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
             ) t GROUP BY fecha ORDER BY fecha",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|(fecha, confirmados, cancelados)| {
                (
                    fecha.to_jiff(),
                    SinMarcar {
                        confirmados: contar(confirmados),
                        cancelados: contar(cancelados),
                    },
                )
            })
            .collect())
    }

    async fn cancelados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeCancelados>, ErrorPersistencia> {
        // El resultado que gana en cada pedido y día para el equipo, como en `resultados`; si es un cancelado, su
        // motivo (el del último cancelado de ese día). Un pedido cuenta una vez en cada producto que lleva.
        let filas: Vec<(bool, Option<i64>, Option<String>, Option<String>, i64)> = sqlx::query_as(
            "WITH g AS ( \
               SELECT id, pedido_id, fecha_operacion, registrada_en, resultado, motivo_id, \
                      CASE resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
               FROM gestion.v_gestion \
               WHERE empresa_id = $1 AND proceso = 'confirmacion' AND fecha_operacion BETWEEN $2 AND $3 \
                 AND ($4::bigint IS NULL OR EXISTS (SELECT 1 FROM pedidos.v_fuente_del_pedido f \
                      WHERE f.empresa_id = $1 AND f.id = v_gestion.pedido_id AND f.fuente_id = $4))), \
             equipo AS ( \
               SELECT DISTINCT ON (fecha_operacion, pedido_id) fecha_operacion, pedido_id, resultado, motivo_id \
               FROM g ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC), \
             cancelados AS ( \
               SELECT e.fecha_operacion AS fecha, e.pedido_id, m.nombre AS motivo \
               FROM equipo e LEFT JOIN gestion.v_motivo m ON m.empresa_id = $1 AND m.id = e.motivo_id \
               WHERE e.resultado = 'cancelado'), \
             productos AS ( \
               SELECT DISTINCT c.fecha, c.pedido_id, c.motivo, l.producto_id_externo, l.nombre_producto \
               FROM cancelados c JOIN pedidos.v_linea l ON l.empresa_id = $1 AND l.pedido_id = c.pedido_id) \
             SELECT con_producto, producto_id_externo, nombre_producto, motivo, sum(pedidos)::bigint FROM ( \
               SELECT false AS con_producto, NULL::bigint AS producto_id_externo, NULL::text AS nombre_producto, \
                      motivo, count(*) AS pedidos \
               FROM cancelados GROUP BY motivo \
               UNION ALL \
               SELECT true, producto_id_externo, nombre_producto, motivo, count(*) \
               FROM productos GROUP BY producto_id_externo, nombre_producto, motivo \
               UNION ALL \
               SELECT false, NULL, NULL, motivo, sum(pedidos) FROM reportes.cancelaciones_borradas \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
               GROUP BY motivo \
               UNION ALL \
               SELECT true, producto_id_externo, nombre_producto, motivo, sum(pedidos) \
               FROM reportes.cancelaciones_por_producto_borradas \
               WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
               GROUP BY producto_id_externo, nombre_producto, motivo \
             ) t GROUP BY 1, 2, 3, 4 ORDER BY 1, 2, 3, 4",
        )
        .bind(empresa.valor())
        .bind(periodo.desde.to_sqlx())
        .bind(periodo.hasta.to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|(con_producto, id_externo, nombre, motivo, pedidos)| {
                let producto = if con_producto {
                    Some(ProductoDelOrigen {
                        id_externo,
                        nombre: nombre.ok_or_else(|| corrupto("producto sin nombre"))?,
                    })
                } else {
                    None
                };
                Ok(FilaDeCancelados {
                    producto,
                    motivo,
                    pedidos: contar(pedidos),
                })
            })
            .collect()
    }

    async fn novedades(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<ConteosDeNovedades, ErrorPersistencia> {
        super::novedades::conteos(c, empresa, periodo, tienda).await
    }
}
