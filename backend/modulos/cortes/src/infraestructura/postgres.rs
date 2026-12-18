//! Los cortes con SQLx: sus tablas (`cortes.*`) y, para la foto, las vistas publicadas de `pedidos` y `gestion`
//! (sin datos personales). Siempre con la RLS de la empresa y el filtro explícito por `empresa_id`.

use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{Corte, NuevoCorte, PedidosAhora, RepositorioCortes};
use crate::dominio::{Cuentas, Fila, GestionDelDia, Horas, Plataforma, SalidaDelDia, Semaforo, Tipo, texto};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CortesPg;

fn contar(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn conteo(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

fn tipo(clave: &str) -> Result<Tipo, ErrorPersistencia> {
    Tipo::desde_clave(clave).ok_or_else(|| corrupto(clave))
}

#[derive(sqlx::FromRow)]
struct FilaCorte {
    id: i64,
    tipo: String,
    fecha: jiff_sqlx::Date,
    hora_programada: Option<jiff_sqlx::Time>,
    tomado_en: jiff_sqlx::Timestamp,
    tomado_por: Option<i64>,
    pendientes: i32,
    verde: i32,
    amarillo: i32,
    naranja: i32,
    rojo: i32,
    creados_dia: i32,
    confirmados_de_creados: i32,
    cancelados_de_creados: i32,
    por_despachar: i32,
    en_camino: i32,
    en_oficina: i32,
    novedad: i32,
    entregados_dia: i32,
    devoluciones_dia: i32,
    confirmados_dia: i32,
    cancelados_dia: i32,
}

#[derive(sqlx::FromRow)]
struct FilaPersona {
    corte_id: i64,
    fila: String,
    usuario_id: Option<i64>,
    gestionados_corte: i32,
    gestionados_dia: i32,
    registros_dia: i32,
    confirmados_corte: i32,
    cancelados_corte: i32,
    confirmados_dia: i32,
    cancelados_dia: i32,
    resultados: String,
}

fn n(v: i32) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

const PLATAFORMA: &str = "pendientes, verde, amarillo, naranja, rojo, creados_dia, confirmados_de_creados, \
    cancelados_de_creados, por_despachar, en_camino, en_oficina, novedad, entregados_dia, devoluciones_dia, \
    confirmados_dia, cancelados_dia";

#[async_trait]
impl RepositorioCortes<UnidadDeTrabajo> for CortesPg {
    async fn horas(&self, c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<Horas, ErrorPersistencia> {
        let filas: Vec<(String, jiff_sqlx::Time)> = sqlx::query_as(
            "SELECT tipo::text, hora FROM cortes.hora_programada WHERE empresa_id = $1 AND activa ORDER BY hora",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut horas = Horas::default();
        for (clave, hora) in filas {
            match tipo(&clave)? {
                Tipo::Gestion => horas.gestion.push(hora.to_jiff()),
                Tipo::Plataforma => horas.plataforma.push(hora.to_jiff()),
            }
        }
        Ok(horas)
    }

    async fn guardar_horas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        horas: &Horas,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("DELETE FROM cortes.hora_programada WHERE empresa_id = $1")
            .bind(empresa.valor())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        let (tipos, textos): (Vec<&str>, Vec<String>) = Tipo::TODOS
            .into_iter()
            .flat_map(|t| horas.de(t).iter().map(move |h| (t.clave(), texto(*h))))
            .unzip();
        sqlx::query(
            "INSERT INTO cortes.hora_programada (empresa_id, tipo, hora) \
             SELECT $1, x.tipo::cortes.tipo, x.hora::time FROM unnest($2::text[], $3::text[]) AS x (tipo, hora)",
        )
        .bind(empresa.valor())
        .bind(&tipos)
        .bind(&textos)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn tomadas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<(Tipo, Time)>, ErrorPersistencia> {
        let filas: Vec<(String, jiff_sqlx::Time)> = sqlx::query_as(
            "SELECT tipo::text, hora_programada FROM cortes.corte \
             WHERE empresa_id = $1 AND fecha = $2 AND hora_programada IS NOT NULL",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|(clave, hora)| Ok((tipo(&clave)?, hora.to_jiff())))
            .collect()
    }

    async fn ultimo_de_gestion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Option<Timestamp>, ErrorPersistencia> {
        let ultimo: Option<jiff_sqlx::Timestamp> = sqlx::query_scalar(
            "SELECT max(tomado_en) FROM cortes.corte WHERE empresa_id = $1 AND fecha = $2 AND tipo = 'gestion'",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(ultimo.map(|t| t.to_jiff()))
    }

    async fn tiendas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        sqlx::query_scalar("SELECT id FROM pedidos.v_fuente WHERE empresa_id = $1 ORDER BY id")
            .bind(empresa.valor())
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)
    }

    async fn pedidos_ahora(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        hoy: Date,
    ) -> Result<PedidosAhora, ErrorPersistencia> {
        let pendientes: Vec<(jiff_sqlx::Date, i64)> = sqlx::query_as(
            "SELECT fecha_creacion, count(*) FROM pedidos.v_pedido \
             WHERE empresa_id = $1 AND grupo = 'pendiente_confirmacion' GROUP BY fecha_creacion",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        // Lo creado hoy y lo que va en cada grupo; lo entregado y devuelto hoy, por el historial de estados (el
        // sistema anterior lo contaba por la fecha de la última actualización en Dropi, que cambia por cualquier
        // motivo).
        #[allow(clippy::type_complexity)]
        let (creados, creados_pendientes, creados_cancelados, por_despachar, en_camino, en_oficina, novedad, entregados, devoluciones): (
            i64, i64, i64, i64, i64, i64, i64, i64, i64,
        ) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE p.fecha_creacion = $2), \
                    count(*) FILTER (WHERE p.fecha_creacion = $2 AND p.grupo = 'pendiente_confirmacion'), \
                    count(*) FILTER (WHERE p.fecha_creacion = $2 AND p.grupo = 'cancelado'), \
                    count(*) FILTER (WHERE p.grupo = 'por_despachar'), \
                    count(*) FILTER (WHERE p.grupo = 'en_camino'), \
                    count(*) FILTER (WHERE p.grupo = 'en_oficina'), \
                    count(*) FILTER (WHERE p.grupo = 'novedad'), \
                    (SELECT count(DISTINCT h.pedido_id) FROM pedidos.v_historial_estado h \
                     WHERE h.empresa_id = $1 AND h.fecha = $2 AND h.grupo = 'entregado'), \
                    (SELECT count(DISTINCT h.pedido_id) FROM pedidos.v_historial_estado h \
                     WHERE h.empresa_id = $1 AND h.fecha = $2 AND h.grupo = 'devolucion') \
             FROM pedidos.v_pedido p \
             WHERE p.empresa_id = $1 \
               AND (p.fecha_creacion = $2 OR p.grupo IN ('por_despachar', 'en_camino', 'en_oficina', 'novedad'))",
        )
        .bind(empresa.valor())
        .bind(hoy.to_sqlx())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(PedidosAhora {
            pendientes_por_dia: pendientes
                .into_iter()
                .map(|(fecha, n)| (fecha.to_jiff(), contar(n)))
                .collect(),
            creados_dia: contar(creados),
            creados_pendientes: contar(creados_pendientes),
            creados_cancelados: contar(creados_cancelados),
            por_despachar: contar(por_despachar),
            en_camino: contar(en_camino),
            en_oficina: contar(en_oficina),
            novedad: contar(novedad),
            entregados_dia: contar(entregados),
            devoluciones_dia: contar(devoluciones),
        })
    }

    async fn gestiones_del_dia(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
        desde: Option<Timestamp>,
    ) -> Result<Vec<GestionDelDia>, ErrorPersistencia> {
        // La tienda, de la fuente del pedido (también si se retiró).
        let filas: Vec<(i64, i64, String, bool, bool, Option<i64>)> = sqlx::query_as(
            "SELECT g.usuario_id, g.pedido_id, g.resultado::text, g.esperando_anticipo, \
                    ($3::timestamptz IS NULL OR g.registrada_en > $3), f.fuente_id \
             FROM gestion.v_gestion g \
             LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = g.empresa_id AND f.id = g.pedido_id \
             WHERE g.empresa_id = $1 AND g.proceso = 'confirmacion' AND g.fecha_operacion = $2 \
               AND g.resultado NOT IN ('confirmado', 'cancelado') \
             ORDER BY g.registrada_en, g.id",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .bind(desde.map(ToSqlx::to_sqlx))
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(
                |(usuario, pedido, resultado, esperando_anticipo, en_corte, tienda)| GestionDelDia {
                    usuario: IdUsuario::nuevo(usuario),
                    pedido,
                    resultado,
                    esperando_anticipo,
                    en_corte,
                    tienda,
                },
            )
            .collect())
    }

    async fn salidas_del_dia(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
        desde: Option<Timestamp>,
    ) -> Result<Vec<SalidaDelDia>, ErrorPersistencia> {
        let filas: Vec<(Option<i64>, bool, bool, Option<i64>)> = sqlx::query_as(
            "SELECT a.usuario_id, a.resultado = 'confirmado', ($3::timestamptz IS NULL OR a.creado_en > $3), f.fuente_id \
             FROM gestion.v_atribucion a \
             LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = a.empresa_id AND f.id = a.pedido_id \
             WHERE a.empresa_id = $1 AND a.fecha_operacion = $2",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .bind(desde.map(ToSqlx::to_sqlx))
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|(usuario, confirmado, en_corte, tienda)| SalidaDelDia {
                usuario: usuario.map(IdUsuario::nuevo),
                confirmado,
                en_corte,
                tienda,
            })
            .collect())
    }

    async fn guardar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        corte: &NuevoCorte,
    ) -> Result<Option<i64>, ErrorPersistencia> {
        let p = &corte.plataforma;
        let id: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "INSERT INTO cortes.corte (empresa_id, tipo, fecha, hora_programada, tomado_en, tomado_por, {PLATAFORMA}) \
             VALUES ($1, $2::cortes.tipo, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, \
                     $19, $20, $21, $22) \
             ON CONFLICT (empresa_id, tipo, fecha, hora_programada) DO NOTHING \
             RETURNING id"
        )))
        .bind(empresa.valor())
        .bind(corte.tipo.clave())
        .bind(corte.fecha.to_sqlx())
        .bind(corte.hora_programada.map(ToSqlx::to_sqlx))
        .bind(corte.tomado_en.to_sqlx())
        .bind(corte.tomado_por.map(IdUsuario::valor))
        .bind(conteo(p.pendientes))
        .bind(conteo(p.semaforo.verde))
        .bind(conteo(p.semaforo.amarillo))
        .bind(conteo(p.semaforo.naranja))
        .bind(conteo(p.semaforo.rojo))
        .bind(conteo(p.creados_dia))
        .bind(conteo(p.confirmados_de_creados))
        .bind(conteo(p.cancelados_de_creados))
        .bind(conteo(p.por_despachar))
        .bind(conteo(p.en_camino))
        .bind(conteo(p.en_oficina))
        .bind(conteo(p.novedad))
        .bind(conteo(p.entregados_dia))
        .bind(conteo(p.devoluciones_dia))
        .bind(conteo(p.confirmados_dia))
        .bind(conteo(p.cancelados_dia))
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let Some(id) = id else {
            return Ok(None);
        };
        if corte.filas.is_empty() {
            return Ok(Some(id));
        }
        let mut tiendas: Vec<Option<i64>> = Vec::new();
        let mut filas: Vec<&str> = Vec::new();
        let mut usuarios: Vec<Option<i64>> = Vec::new();
        let mut columnas: [Vec<i32>; 7] = Default::default();
        let mut resultados: Vec<String> = Vec::new();
        let todas = corte.filas.iter().map(|f| (None, f));
        let de_cada_tienda = corte
            .por_tienda
            .iter()
            .flat_map(|(tienda, filas)| filas.iter().map(|f| (Some(*tienda), f)));
        for (tienda, (fila, cuentas)) in todas.chain(de_cada_tienda) {
            tiendas.push(tienda);
            let (clave, usuario) = match fila {
                Fila::Persona(u) => ("persona", Some(u.valor())),
                Fila::SinMarcar => ("sin_marcar", None),
                Fila::Equipo => ("equipo", None),
            };
            filas.push(clave);
            usuarios.push(usuario);
            for (columna, valor) in columnas.iter_mut().zip([
                cuentas.gestionados_corte,
                cuentas.gestionados_dia,
                cuentas.registros_dia,
                cuentas.confirmados_corte,
                cuentas.cancelados_corte,
                cuentas.confirmados_dia,
                cuentas.cancelados_dia,
            ]) {
                columna.push(conteo(valor));
            }
            resultados.push(serde_json::to_string(&cuentas.resultados).unwrap_or_else(|_| "{}".to_owned()));
        }
        let [gc, gd, rd, cc, xc, cd, xd] = columnas;
        sqlx::query(
            "INSERT INTO cortes.corte_persona (empresa_id, corte_id, fila, usuario_id, gestionados_corte, \
                    gestionados_dia, registros_dia, confirmados_corte, cancelados_corte, confirmados_dia, \
                    cancelados_dia, resultados, fuente_id) \
             SELECT $1, $2, x.fila::cortes.fila, x.usuario, x.gc, x.gd, x.rd, x.cc, x.xc, x.cd, x.xd, x.r::jsonb, \
                    x.tienda \
             FROM unnest($3::text[], $4::bigint[], $5::int[], $6::int[], $7::int[], $8::int[], $9::int[], \
                         $10::int[], $11::int[], $12::text[], $13::bigint[]) \
                  AS x (fila, usuario, gc, gd, rd, cc, xc, cd, xd, r, tienda)",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(&filas)
        .bind(&usuarios)
        .bind(&gc)
        .bind(&gd)
        .bind(&rd)
        .bind(&cc)
        .bind(&xc)
        .bind(&cd)
        .bind(&xd)
        .bind(&resultados)
        .bind(&tiendas)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(Some(id))
    }

    async fn cortes(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        desde: Date,
        hasta: Date,
        tienda: Option<i64>,
    ) -> Result<Vec<Corte>, ErrorPersistencia> {
        let cortes: Vec<FilaCorte> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, tipo::text AS tipo, fecha, hora_programada, tomado_en, tomado_por, {PLATAFORMA} \
             FROM cortes.corte WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 \
             ORDER BY tomado_en DESC, id DESC"
        )))
        .bind(empresa.valor())
        .bind(desde.to_sqlx())
        .bind(hasta.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let ids: Vec<i64> = cortes.iter().map(|f| f.id).collect();
        let personas: Vec<FilaPersona> = sqlx::query_as(
            "SELECT corte_id, fila::text AS fila, usuario_id, gestionados_corte, gestionados_dia, registros_dia, \
                    confirmados_corte, cancelados_corte, confirmados_dia, cancelados_dia, resultados::text AS resultados \
             FROM cortes.corte_persona \
             WHERE empresa_id = $1 AND corte_id = ANY($2) AND fuente_id IS NOT DISTINCT FROM $3 \
             ORDER BY corte_id, fila, usuario_id",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut filas: HashMap<i64, Vec<(Fila, Cuentas)>> = HashMap::new();
        for f in personas {
            let fila = match (f.fila.as_str(), f.usuario_id) {
                ("persona", Some(u)) => Fila::Persona(IdUsuario::nuevo(u)),
                ("sin_marcar", None) => Fila::SinMarcar,
                ("equipo", None) => Fila::Equipo,
                (otra, _) => return Err(corrupto(otra)),
            };
            let resultados: BTreeMap<String, u32> =
                serde_json::from_str(&f.resultados).map_err(|_| corrupto("resultados"))?;
            filas.entry(f.corte_id).or_default().push((
                fila,
                Cuentas {
                    gestionados_corte: n(f.gestionados_corte),
                    gestionados_dia: n(f.gestionados_dia),
                    registros_dia: n(f.registros_dia),
                    confirmados_corte: n(f.confirmados_corte),
                    cancelados_corte: n(f.cancelados_corte),
                    confirmados_dia: n(f.confirmados_dia),
                    cancelados_dia: n(f.cancelados_dia),
                    resultados,
                },
            ));
        }
        cortes
            .into_iter()
            .map(|f| {
                Ok(Corte {
                    id: f.id,
                    datos: NuevoCorte {
                        tipo: tipo(&f.tipo)?,
                        fecha: f.fecha.to_jiff(),
                        hora_programada: f.hora_programada.map(|h| h.to_jiff()),
                        tomado_en: f.tomado_en.to_jiff(),
                        tomado_por: f.tomado_por.map(IdUsuario::nuevo),
                        plataforma: Plataforma {
                            pendientes: n(f.pendientes),
                            semaforo: Semaforo {
                                verde: n(f.verde),
                                amarillo: n(f.amarillo),
                                naranja: n(f.naranja),
                                rojo: n(f.rojo),
                            },
                            creados_dia: n(f.creados_dia),
                            confirmados_de_creados: n(f.confirmados_de_creados),
                            cancelados_de_creados: n(f.cancelados_de_creados),
                            por_despachar: n(f.por_despachar),
                            en_camino: n(f.en_camino),
                            en_oficina: n(f.en_oficina),
                            novedad: n(f.novedad),
                            entregados_dia: n(f.entregados_dia),
                            devoluciones_dia: n(f.devoluciones_dia),
                            confirmados_dia: n(f.confirmados_dia),
                            cancelados_dia: n(f.cancelados_dia),
                        },
                        filas: filas.remove(&f.id).unwrap_or_default(),
                        por_tienda: Vec::new(),
                    },
                })
            })
            .collect()
    }
}
