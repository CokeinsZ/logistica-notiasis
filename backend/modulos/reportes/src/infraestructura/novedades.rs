//! NOV-02 a NOV-05 · Las consultas del análisis de novedades (fase 12). La misma parte de SQL arma los pedidos con
//! novedad y los de cada motivo para la pantalla y para los totales de lo que se borra: así dan lo mismo antes y
//! después del borrado.
//!
//! De `pedidos` se leen las vistas publicadas (`v_pedido`, `v_novedad`, `v_motivo_novedad`) y de `gestion`,
//! `v_gestion` (el seguimiento: «Solucionado» y si el equipo gestionó la novedad).

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use super::postgres::DESPACHADOS;
use crate::dominio::Periodo;
use crate::dominio::novedades::{ConteosDeNovedades, Enviados, FilaDeMotivo, FilaDePedidos, Motivo};

/// Las tablas de lo que se analiza, para un filtro de `pedidos.v_pedido` (`p`) fijo del código (nunca con datos: van
/// como parámetros):
///
/// - `base`: los pedidos del filtro que la transportadora ya recogió;
/// - `sol`: cada novedad de ellos, con su motivo, si la transportadora dijo algo (`con_texto`) y si se solucionó en
///   Dropi o en el seguimiento antes de la siguiente;
/// - `por_pedido`: cada pedido con novedad, con la solución de su última novedad, si el equipo la gestionó y cuántas
///   tuvo;
/// - `por_motivo`: lo mismo por pedido y motivo.
pub(crate) fn novedades_de(filtro: &str) -> String {
    format!(
        "base AS ( \
           SELECT p.id, p.empresa_id, p.fecha_creacion, p.fuente_id, p.transportadora, p.grupo \
           FROM pedidos.v_pedido p WHERE {filtro} AND p.grupo IN {DESPACHADOS}), \
         nov AS ( \
           SELECT n.id, n.empresa_id, n.pedido_id, n.ocurrida_en, n.motivo_id, n.con_texto, n.solucionada_en, \
                  lead(n.ocurrida_en) OVER (PARTITION BY n.pedido_id ORDER BY n.ocurrida_en, n.id) AS siguiente \
           FROM pedidos.v_novedad n JOIN base b ON b.id = n.pedido_id AND b.empresa_id = n.empresa_id), \
         sol AS ( \
           SELECT x.id, x.pedido_id, x.ocurrida_en, x.motivo_id, x.motivo_id IS NOT NULL OR x.con_texto AS con_texto, \
                  x.solucionada_en IS NOT NULL OR EXISTS ( \
                    SELECT 1 FROM gestion.v_gestion g \
                    WHERE g.empresa_id = x.empresa_id AND g.pedido_id = x.pedido_id AND g.proceso = 'novedad' \
                      AND g.resultado = 'solucionado' AND g.registrada_en >= x.ocurrida_en \
                      AND (x.siguiente IS NULL OR g.registrada_en < x.siguiente)) AS solucion \
           FROM nov x), \
         gestionados AS ( \
           SELECT DISTINCT g.pedido_id FROM gestion.v_gestion g JOIN base b ON b.id = g.pedido_id \
           WHERE g.empresa_id = b.empresa_id AND g.proceso = 'novedad'), \
         por_pedido AS ( \
           SELECT b.empresa_id, b.fecha_creacion, b.fuente_id, b.transportadora, b.grupo, \
                  (array_agg(s.solucion ORDER BY s.ocurrida_en DESC, s.id DESC))[1] AS solucion, \
                  EXISTS (SELECT 1 FROM gestionados g WHERE g.pedido_id = b.id) AS gestionado, \
                  count(*) AS novedades \
           FROM base b JOIN sol s ON s.pedido_id = b.id \
           GROUP BY b.id, b.empresa_id, b.fecha_creacion, b.fuente_id, b.transportadora, b.grupo), \
         por_motivo AS ( \
           SELECT b.empresa_id, b.fecha_creacion, b.fuente_id, b.transportadora, b.grupo, m.nombre AS motivo, \
                  s.con_texto, (array_agg(s.solucion ORDER BY s.ocurrida_en DESC, s.id DESC))[1] AS solucion, \
                  EXISTS (SELECT 1 FROM gestionados g WHERE g.pedido_id = b.id) AS gestionado, \
                  count(*) AS novedades \
           FROM base b JOIN sol s ON s.pedido_id = b.id \
           LEFT JOIN pedidos.v_motivo_novedad m ON m.empresa_id = b.empresa_id AND m.id = s.motivo_id \
           GROUP BY b.id, b.empresa_id, b.fecha_creacion, b.fuente_id, b.transportadora, b.grupo, m.nombre, \
                    s.con_texto)"
    )
}

/// El filtro del periodo y la tienda ($1 empresa, $2 y $3 los días, $4 la tienda o NULL).
const DEL_PERIODO: &str =
    "p.empresa_id = $1 AND p.fecha_creacion BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR p.fuente_id = $4)";
/// Lo mismo en los totales de lo borrado.
const BORRADOS_DEL_PERIODO: &str =
    "empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4)";
const TRANSPORTADORA: &str = "coalesce(nullif(transportadora, ''), 'Sin transportadora')";

/// Una fila de los conteos: `enviado` (por transportadora), `pedido` (por transportadora, grupo, solución y gestión) o
/// `motivo` (lo mismo por motivo).
#[derive(sqlx::FromRow)]
struct FilaDeConteo {
    tipo: String,
    transportadora: String,
    motivo: Option<String>,
    con_texto: bool,
    grupo: Option<String>,
    solucion: bool,
    gestionado: bool,
    pedidos: i64,
    novedades: i64,
}

fn contar(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// NOV-02 a NOV-05 · Los conteos del periodo (también lo borrado), en una sola consulta: los enviados de cada
/// transportadora, los pedidos con novedad por transportadora, grupo, solución y gestión, y lo mismo por motivo.
/// Ordenados.
pub(crate) async fn conteos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    periodo: Periodo,
    tienda: Option<i64>,
) -> Result<ConteosDeNovedades, ErrorPersistencia> {
    let cte = novedades_de(DEL_PERIODO);
    let filas: Vec<FilaDeConteo> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH {cte} \
         SELECT tipo, {TRANSPORTADORA} AS transportadora, motivo, con_texto, grupo::text AS grupo, solucion, \
                gestionado, sum(pedidos)::bigint AS pedidos, sum(novedades)::bigint AS novedades \
         FROM ( \
           SELECT 'enviado' AS tipo, transportadora, NULL::text AS motivo, false AS con_texto, \
                  NULL::pedidos.grupo_estado AS grupo, false AS solucion, false AS gestionado, 1 AS pedidos, \
                  0::bigint AS novedades \
           FROM base \
           UNION ALL \
           SELECT 'enviado', transportadora, NULL, false, NULL, false, false, pedidos, 0 \
           FROM reportes.pedidos_borrados WHERE {BORRADOS_DEL_PERIODO} AND grupo IN {DESPACHADOS} \
           UNION ALL \
           SELECT 'pedido', transportadora, NULL, false, grupo, solucion, gestionado, 1, novedades FROM por_pedido \
           UNION ALL \
           SELECT 'pedido', transportadora, NULL, false, grupo, solucion, gestionado, pedidos, novedades \
           FROM reportes.pedidos_con_novedad_borrados WHERE {BORRADOS_DEL_PERIODO} \
           UNION ALL \
           SELECT 'motivo', transportadora, motivo, con_texto, grupo, solucion, gestionado, 1, novedades \
           FROM por_motivo \
           UNION ALL \
           SELECT 'motivo', transportadora, motivo, con_texto, grupo, solucion, gestionado, pedidos, novedades \
           FROM reportes.motivos_de_novedad_borrados WHERE {BORRADOS_DEL_PERIODO} \
         ) x GROUP BY 1, 2, 3, 4, 5, 6, 7 ORDER BY 1, 2, 3, 4, 5, 6, 7"
    )))
    .bind(empresa.valor())
    .bind(jiff_sqlx::ToSqlx::to_sqlx(periodo.desde))
    .bind(jiff_sqlx::ToSqlx::to_sqlx(periodo.hasta))
    .bind(tienda)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let mut conteos = ConteosDeNovedades::default();
    for f in filas {
        let grupo = || {
            f.grupo
                .clone()
                .ok_or_else(|| ErrorPersistencia::Otro("conteo de novedades sin grupo".into()))
        };
        match f.tipo.as_str() {
            "enviado" => conteos.enviados.push(Enviados {
                transportadora: f.transportadora,
                pedidos: contar(f.pedidos),
            }),
            "pedido" => conteos.pedidos.push(FilaDePedidos {
                grupo: grupo()?,
                transportadora: f.transportadora,
                solucion: f.solucion,
                gestionado: f.gestionado,
                pedidos: contar(f.pedidos),
                novedades: contar(f.novedades),
            }),
            _ => conteos.motivos.push(FilaDeMotivo {
                grupo: grupo()?,
                motivo: match (f.motivo, f.con_texto) {
                    (Some(nombre), _) => Motivo::Regla(nombre),
                    (None, true) => Motivo::Otros,
                    (None, false) => Motivo::SinTexto,
                },
                transportadora: f.transportadora,
                solucion: f.solucion,
                gestionado: f.gestionado,
                pedidos: contar(f.pedidos),
                novedades: contar(f.novedades),
            }),
        }
    }
    Ok(conteos)
}

/// Retención · Guarda los totales del análisis de los pedidos que se van a borrar ($1 empresa, $2 sus ID), sumados a
/// los que ya había.
pub(crate) async fn guardar_borrados(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    let cte = novedades_de("p.empresa_id = $1 AND p.id = ANY($2)");
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH {cte} \
         INSERT INTO reportes.pedidos_con_novedad_borrados AS t \
           (empresa_id, fecha, fuente_id, transportadora, grupo, solucion, gestionado, pedidos, novedades) \
         SELECT empresa_id, fecha_creacion, fuente_id, transportadora, grupo, solucion, gestionado, count(*), \
                sum(novedades) \
         FROM por_pedido GROUP BY 1, 2, 3, 4, 5, 6, 7 \
         ON CONFLICT ON CONSTRAINT pedidos_con_novedad_borrados_uk \
         DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, novedades = t.novedades + EXCLUDED.novedades"
    )))
    .bind(empresa.valor())
    .bind(pedidos)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH {cte} \
         INSERT INTO reportes.motivos_de_novedad_borrados AS t \
           (empresa_id, fecha, fuente_id, transportadora, motivo, con_texto, grupo, solucion, gestionado, pedidos, \
            novedades) \
         SELECT empresa_id, fecha_creacion, fuente_id, transportadora, motivo, con_texto, grupo, solucion, gestionado, \
                count(*), sum(novedades) \
         FROM por_motivo GROUP BY 1, 2, 3, 4, 5, 6, 7, 8, 9 \
         ON CONFLICT ON CONSTRAINT motivos_de_novedad_borrados_uk \
         DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, novedades = t.novedades + EXCLUDED.novedades"
    )))
    .bind(empresa.valor())
    .bind(pedidos)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}
