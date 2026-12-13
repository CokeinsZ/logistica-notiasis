//! Las tablas de `gestion` con SQLx, siempre con la RLS de la empresa y el filtro por `empresa_id`.

use std::collections::HashMap;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{
    Anticipo, Atribucion, Etiqueta, Motivo, Nota, NotasDelPedido, NuevaGestion, NuevaNota,
    RepositorioGestion, Resultados,
};
use crate::dominio::anticipo::{DatosAnticipo, MedioDePago};
use crate::dominio::motivo::DatosMotivo;
use crate::dominio::nota::{DatosEtiqueta, DatosNota};
use crate::dominio::{Gestion, Resultado};

/// Una marca de hace más de estos días ya no cuenta como «por pasar a Dropi»: Dropi ya debió moverlo (y así la
/// consulta no recorre toda la historia).
pub(crate) const DIAS_DE_UNA_MARCA: i32 = 30;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GestionPg;

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

fn resultado(clave: &str) -> Result<Resultado, ErrorPersistencia> {
    Resultado::desde_clave(clave).ok_or_else(|| corrupto(clave))
}

fn contar(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

// ---------------------------------------------------------------------------------------------------
// Gestiones
// ---------------------------------------------------------------------------------------------------

const COLUMNAS_GESTION: &str = "g.id, g.pedido_id, g.resultado::text AS resultado, g.usuario_id, g.registrada_en, \
     g.fecha_operacion, g.hora_operacion, g.programada_para, g.esperando_anticipo, g.nota, g.motivo_id, \
     (SELECT m.nombre FROM gestion.motivo m WHERE m.empresa_id = g.empresa_id AND m.id = g.motivo_id) AS motivo";

#[derive(sqlx::FromRow)]
struct FilaGestion {
    id: i64,
    pedido_id: i64,
    resultado: String,
    usuario_id: i64,
    registrada_en: jiff_sqlx::Timestamp,
    fecha_operacion: jiff_sqlx::Date,
    hora_operacion: jiff_sqlx::Time,
    programada_para: Option<jiff_sqlx::Date>,
    esperando_anticipo: bool,
    nota: Option<String>,
    motivo_id: Option<i64>,
    motivo: Option<String>,
}

impl TryFrom<FilaGestion> for Gestion {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaGestion) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            pedido: f.pedido_id,
            resultado: resultado(&f.resultado)?,
            usuario: IdUsuario::nuevo(f.usuario_id),
            registrada_en: f.registrada_en.to_jiff(),
            fecha: f.fecha_operacion.to_jiff(),
            hora: f.hora_operacion.to_jiff(),
            programada_para: f.programada_para.map(|d| d.to_jiff()),
            esperando_anticipo: f.esperando_anticipo,
            nota: f.nota,
            motivo: f.motivo_id.zip(f.motivo),
        })
    }
}

fn gestiones(filas: Vec<FilaGestion>) -> Result<Vec<Gestion>, ErrorPersistencia> {
    filas.into_iter().map(Gestion::try_from).collect()
}

/// La última gestión vigente de cada pedido de `candidatos` (una subconsulta con `$1` la empresa).
fn ultimas(candidatos: &str) -> String {
    format!(
        "SELECT DISTINCT ON (g.pedido_id) g.pedido_id, g.usuario_id, g.resultado, g.programada_para \
         FROM gestion.gestion g \
         WHERE g.empresa_id = $1 AND g.anulada_en IS NULL AND g.proceso = 'confirmacion' \
           AND g.pedido_id IN ({candidatos}) \
         ORDER BY g.pedido_id, g.registrada_en DESC, g.id DESC"
    )
}

// ---------------------------------------------------------------------------------------------------
// Atribución
// ---------------------------------------------------------------------------------------------------

const COLUMNAS_ATRIBUCION: &str = "historial_estado_id, pedido_id, resultado::text AS resultado, usuario_id, \
     gestion_id, ocurrido_en, fecha_operacion";

#[derive(sqlx::FromRow)]
struct FilaAtribucion {
    historial_estado_id: i64,
    pedido_id: i64,
    resultado: String,
    usuario_id: Option<i64>,
    gestion_id: Option<i64>,
    ocurrido_en: jiff_sqlx::Timestamp,
    fecha_operacion: jiff_sqlx::Date,
}

impl TryFrom<FilaAtribucion> for Atribucion {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaAtribucion) -> Result<Self, Self::Error> {
        Ok(Self {
            historial: f.historial_estado_id,
            pedido: f.pedido_id,
            resultado: resultado(&f.resultado)?,
            marca: f
                .usuario_id
                .zip(f.gestion_id)
                .map(|(u, g)| (IdUsuario::nuevo(u), g)),
            ocurrido_en: f.ocurrido_en.to_jiff(),
            fecha: f.fecha_operacion.to_jiff(),
        })
    }
}

async fn atribuciones_donde(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    condicion: &str,
    valor: i64,
) -> Result<Vec<Atribucion>, ErrorPersistencia> {
    let filas: Vec<FilaAtribucion> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNAS_ATRIBUCION} FROM gestion.atribucion \
         WHERE empresa_id = $1 AND {condicion} = $2 ORDER BY ocurrido_en, historial_estado_id"
    )))
    .bind(empresa.valor())
    .bind(valor)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    filas.into_iter().map(Atribucion::try_from).collect()
}

// ---------------------------------------------------------------------------------------------------
// Notas y etiquetas
// ---------------------------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct FilaNota {
    id: i64,
    pedido_id: i64,
    usuario_id: i64,
    texto: Option<String>,
    estado_externo_id: Option<i64>,
    creada_en: jiff_sqlx::Timestamp,
}

/// Notas sin borrar cuya `columna` está en `valores`, con sus etiquetas por el orden de las etiquetas.
async fn notas_donde(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    columna: &str,
    valores: &[i64],
) -> Result<Vec<Nota>, ErrorPersistencia> {
    let filas: Vec<FilaNota> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT n.id, n.pedido_id, n.usuario_id, n.texto, n.estado_externo_id, n.creada_en FROM gestion.nota n \
         WHERE n.empresa_id = $1 AND n.borrada_en IS NULL AND n.{columna} = ANY($2) ORDER BY n.creada_en, n.id"
    )))
    .bind(empresa.valor())
    .bind(valores)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let ids: Vec<i64> = filas.iter().map(|f| f.id).collect();
    let etiquetas: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT ne.nota_id, e.id, e.nombre FROM gestion.nota_etiqueta ne \
         JOIN gestion.etiqueta e ON e.empresa_id = ne.empresa_id AND e.id = ne.etiqueta_id \
         WHERE ne.empresa_id = $1 AND ne.nota_id = ANY($2) ORDER BY ne.nota_id, e.orden, e.nombre",
    )
    .bind(empresa.valor())
    .bind(&ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let mut por_nota: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for (nota, id, nombre) in etiquetas {
        por_nota.entry(nota).or_default().push((id, nombre));
    }
    Ok(filas
        .into_iter()
        .map(|f| Nota {
            etiquetas: por_nota.remove(&f.id).unwrap_or_default(),
            id: f.id,
            pedido: f.pedido_id,
            usuario: IdUsuario::nuevo(f.usuario_id),
            texto: f.texto,
            estado_externo_id: f.estado_externo_id.unwrap_or_default(),
            creada_en: f.creada_en.to_jiff(),
        })
        .collect())
}

const COLUMNAS_ETIQUETA: &str = "e.id, e.nombre, e.activa, e.orden, e.version, \
     (SELECT count(*) FROM gestion.nota_etiqueta ne WHERE ne.empresa_id = e.empresa_id AND ne.etiqueta_id = e.id) AS notas";

#[derive(sqlx::FromRow)]
struct FilaEtiqueta {
    id: i64,
    nombre: String,
    activa: bool,
    orden: i16,
    version: i32,
    notas: i64,
}

impl From<FilaEtiqueta> for Etiqueta {
    fn from(f: FilaEtiqueta) -> Self {
        Self {
            id: f.id,
            datos: DatosEtiqueta {
                nombre: f.nombre,
                activa: f.activa,
                orden: f.orden,
            },
            version: f.version,
            notas: contar(f.notas),
        }
    }
}

const COLUMNAS_MOTIVO: &str = "m.id, m.nombre, m.activo, m.orden, m.version, \
     (SELECT count(*) FROM gestion.gestion g WHERE g.empresa_id = m.empresa_id AND g.motivo_id = m.id) AS gestiones";

#[derive(sqlx::FromRow)]
struct FilaMotivo {
    id: i64,
    nombre: String,
    activo: bool,
    orden: i16,
    version: i32,
    gestiones: i64,
}

impl From<FilaMotivo> for Motivo {
    fn from(f: FilaMotivo) -> Self {
        Self {
            id: f.id,
            datos: DatosMotivo {
                nombre: f.nombre,
                activo: f.activo,
                orden: f.orden,
            },
            version: f.version,
            gestiones: contar(f.gestiones),
        }
    }
}

/// Los motivos son del proceso de confirmación (los de novedades y oficina llegan con ellas).
async fn motivo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
) -> Result<Option<Motivo>, ErrorPersistencia> {
    let fila: Option<FilaMotivo> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNAS_MOTIVO} FROM gestion.motivo m \
         WHERE m.empresa_id = $1 AND m.id = $2 AND m.proceso = 'confirmacion'"
    )))
    .bind(empresa.valor())
    .bind(id)
    .fetch_optional(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(fila.map(Motivo::from))
}

async fn etiqueta(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
) -> Result<Option<Etiqueta>, ErrorPersistencia> {
    let fila: Option<FilaEtiqueta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNAS_ETIQUETA} FROM gestion.etiqueta e WHERE e.empresa_id = $1 AND e.id = $2"
    )))
    .bind(empresa.valor())
    .bind(id)
    .fetch_optional(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(fila.map(Etiqueta::from))
}

// ---------------------------------------------------------------------------------------------------
// Anticipos
// ---------------------------------------------------------------------------------------------------

const COLUMNAS_ANTICIPO: &str = "id, pedido_id, monto::bigint AS monto, medio::text AS medio, referencia, \
     comprobante_id, registrado_por, registrado_en, anulado_por, anulado_en";

#[derive(sqlx::FromRow)]
struct FilaAnticipo {
    id: i64,
    pedido_id: i64,
    monto: i64,
    medio: String,
    referencia: Option<String>,
    comprobante_id: Option<i64>,
    registrado_por: i64,
    registrado_en: jiff_sqlx::Timestamp,
    anulado_por: Option<i64>,
    anulado_en: Option<jiff_sqlx::Timestamp>,
}

impl TryFrom<FilaAnticipo> for Anticipo {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaAnticipo) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            pedido: f.pedido_id,
            datos: DatosAnticipo {
                monto: f.monto,
                medio: MedioDePago::desde_clave(&f.medio).ok_or_else(|| corrupto(&f.medio))?,
                referencia: f.referencia,
                comprobante: f.comprobante_id,
            },
            registrado_por: IdUsuario::nuevo(f.registrado_por),
            registrado_en: f.registrado_en.to_jiff(),
            anulado: f
                .anulado_por
                .zip(f.anulado_en)
                .map(|(u, en)| (IdUsuario::nuevo(u), en.to_jiff())),
        })
    }
}

#[async_trait]
impl RepositorioGestion<UnidadDeTrabajo> for GestionPg {
    async fn gestiones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<Gestion>, ErrorPersistencia> {
        if pedidos.is_empty() {
            return Ok(Vec::new());
        }
        let filas: Vec<FilaGestion> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_GESTION} FROM gestion.gestion g \
             WHERE g.empresa_id = $1 AND g.pedido_id = ANY($2) AND g.anulada_en IS NULL AND g.proceso = 'confirmacion' \
             ORDER BY g.registrada_en, g.id"
        )))
        .bind(empresa.valor())
        .bind(pedidos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        gestiones(filas)
    }

    async fn registrar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        nueva: &NuevaGestion,
    ) -> Result<Gestion, ErrorPersistencia> {
        let fila: FilaGestion = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO gestion.gestion AS g (empresa_id, pedido_id, resultado, usuario_id, registrada_en, \
                 fecha_operacion, hora_operacion, programada_para, esperando_anticipo, nota, motivo_id) \
             VALUES ($1, $2, $3::gestion.resultado, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING {COLUMNAS_GESTION}"
        )))
        .bind(empresa.valor())
        .bind(nueva.pedido)
        .bind(nueva.datos.resultado.clave())
        .bind(nueva.usuario.valor())
        .bind(nueva.registrada_en.to_sqlx())
        .bind(nueva.fecha.to_sqlx())
        .bind(nueva.hora.to_sqlx())
        .bind(nueva.datos.programada_para.map(ToSqlx::to_sqlx))
        .bind(nueva.datos.esperando_anticipo)
        .bind(nueva.datos.nota.as_deref())
        .bind(nueva.datos.motivo)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Gestion::try_from(fila)
    }

    async fn gestion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Gestion>, ErrorPersistencia> {
        let fila: Option<FilaGestion> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_GESTION} FROM gestion.gestion g \
             WHERE g.empresa_id = $1 AND g.id = $2 AND g.anulada_en IS NULL AND g.proceso = 'confirmacion'"
        )))
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(Gestion::try_from).transpose()
    }

    async fn anular(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE gestion.gestion SET anulada_en = $3, anulada_por = $4 \
             WHERE empresa_id = $1 AND id = $2 AND anulada_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(ahora.to_sqlx())
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        Ok(filas == 1)
    }

    async fn marcados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        // Candidatos: los pedidos con una marca vigente reciente (usa `gestion_fecha_idx`).
        let candidatos = format!(
            "SELECT m.pedido_id FROM gestion.gestion m \
             WHERE m.empresa_id = $1 AND m.anulada_en IS NULL AND m.resultado IN ('confirmado', 'cancelado') \
               AND m.fecha_operacion >= current_date - {DIAS_DE_UNA_MARCA}"
        );
        let ids: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT u.pedido_id FROM ({}) u WHERE u.resultado IN ('confirmado', 'cancelado') ORDER BY u.pedido_id",
            ultimas(&candidatos)
        )))
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(ids)
    }

    async fn programados_para(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<(i64, IdUsuario)>, ErrorPersistencia> {
        // Candidatos: los programados vigentes para ese día (usa `gestion_programada_idx`).
        let candidatos = "SELECT p.pedido_id FROM gestion.gestion p \
             WHERE p.empresa_id = $1 AND p.anulada_en IS NULL AND p.programada_para = $2";
        let filas: Vec<(i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT u.pedido_id, u.usuario_id FROM ({}) u \
             WHERE u.resultado = 'programado' AND u.programada_para = $2 ORDER BY u.pedido_id",
            ultimas(candidatos)
        )))
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(|(p, u)| (p, IdUsuario::nuevo(u))).collect())
    }

    async fn resultados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
        usuario: Option<IdUsuario>,
    ) -> Result<Resultados, ErrorPersistencia> {
        // Uno por pedido: confirmado gana a cancelado y este a gestionado (como `gestion.v_resultado_diario`).
        let filas: Vec<(String, i64)> = sqlx::query_as(
            "SELECT r.resultado, count(*) FROM ( \
                 SELECT DISTINCT ON (g.pedido_id) g.pedido_id, \
                        CASE g.resultado WHEN 'confirmado' THEN 'confirmado' WHEN 'cancelado' THEN 'cancelado' \
                             ELSE 'gestionado' END AS resultado \
                 FROM gestion.gestion g \
                 WHERE g.empresa_id = $1 AND g.fecha_operacion = $2 AND g.anulada_en IS NULL \
                   AND g.proceso = 'confirmacion' \
                   AND ($3::bigint IS NULL OR g.usuario_id = $3) \
                 ORDER BY g.pedido_id, \
                          CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END DESC, \
                          g.registrada_en DESC \
             ) r GROUP BY r.resultado",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .bind(usuario.map(IdUsuario::valor))
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut r = Resultados::default();
        for (resultado, n) in filas {
            match resultado.as_str() {
                "confirmado" => r.confirmados = contar(n),
                "cancelado" => r.cancelados = contar(n),
                _ => r.gestionados = contar(n),
            }
        }
        Ok(r)
    }

    async fn marcados_el_dia(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        sqlx::query_scalar(
            "SELECT DISTINCT pedido_id FROM gestion.gestion \
             WHERE empresa_id = $1 AND fecha_operacion = $2 AND anulada_en IS NULL \
               AND resultado IN ('confirmado', 'cancelado') ORDER BY pedido_id",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn quienes_gestionaron(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT usuario_id FROM gestion.gestion \
             WHERE empresa_id = $1 AND fecha_operacion = $2 AND anulada_en IS NULL AND proceso = 'confirmacion' \
             ORDER BY usuario_id",
        )
        .bind(empresa.valor())
        .bind(fecha.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(ids.into_iter().map(IdUsuario::nuevo).collect())
    }

    async fn atribuir(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        atribuciones: &[Atribucion],
    ) -> Result<(), ErrorPersistencia> {
        if atribuciones.is_empty() {
            return Ok(());
        }
        let historiales: Vec<i64> = atribuciones.iter().map(|a| a.historial).collect();
        let pedidos: Vec<i64> = atribuciones.iter().map(|a| a.pedido).collect();
        let resultados: Vec<&str> = atribuciones.iter().map(|a| a.resultado.clave()).collect();
        let usuarios: Vec<Option<i64>> = atribuciones
            .iter()
            .map(|a| a.marca.map(|(u, _)| u.valor()))
            .collect();
        let marcas: Vec<Option<i64>> = atribuciones.iter().map(|a| a.marca.map(|(_, g)| g)).collect();
        let ocurridos: Vec<jiff_sqlx::Timestamp> =
            atribuciones.iter().map(|a| a.ocurrido_en.to_sqlx()).collect();
        let fechas: Vec<jiff_sqlx::Date> = atribuciones.iter().map(|a| a.fecha.to_sqlx()).collect();
        // Cada fila del historial se atribuye una vez: si la sincronización se repitiera, no cambia nada.
        sqlx::query(
            "INSERT INTO gestion.atribucion (historial_estado_id, empresa_id, pedido_id, resultado, usuario_id, \
                 gestion_id, ocurrido_en, fecha_operacion) \
             SELECT a.historial, $1, a.pedido, a.resultado::gestion.resultado, a.usuario, a.gestion, a.ocurrido, a.fecha \
             FROM unnest($2::bigint[], $3::bigint[], $4::text[], $5::bigint[], $6::bigint[], $7::timestamptz[], \
                         $8::date[]) AS a(historial, pedido, resultado, usuario, gestion, ocurrido, fecha) \
             ON CONFLICT (historial_estado_id) DO NOTHING",
        )
        .bind(empresa.valor())
        .bind(&historiales)
        .bind(&pedidos)
        .bind(&resultados)
        .bind(&usuarios)
        .bind(&marcas)
        .bind(&ocurridos)
        .bind(&fechas)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn atribucion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        historial: i64,
    ) -> Result<Option<Atribucion>, ErrorPersistencia> {
        Ok(atribuciones_donde(c, empresa, "historial_estado_id", historial)
            .await?
            .into_iter()
            .next())
    }

    async fn atribuciones_de(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        gestion: i64,
    ) -> Result<Vec<Atribucion>, ErrorPersistencia> {
        atribuciones_donde(c, empresa, "gestion_id", gestion).await
    }

    async fn atribuciones_del_pedido(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Atribucion>, ErrorPersistencia> {
        atribuciones_donde(c, empresa, "pedido_id", pedido).await
    }

    async fn reatribuir(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        historial: i64,
        marca: Option<(IdUsuario, i64)>,
        solo_sin_marcar: bool,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE gestion.atribucion SET usuario_id = $3, gestion_id = $4 \
             WHERE empresa_id = $1 AND historial_estado_id = $2 AND (NOT $5 OR usuario_id IS NULL)",
        )
        .bind(empresa.valor())
        .bind(historial)
        .bind(marca.map(|(u, _)| u.valor()))
        .bind(marca.map(|(_, g)| g))
        .bind(solo_sin_marcar)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        Ok(filas == 1)
    }

    async fn notas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Nota>, ErrorPersistencia> {
        notas_donde(c, empresa, "pedido_id", &[pedido]).await
    }

    async fn notas_de(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<HashMap<i64, NotasDelPedido>, ErrorPersistencia> {
        if pedidos.is_empty() {
            return Ok(HashMap::new());
        }
        let cuantas: Vec<(i64, i64, i64)> = sqlx::query_as(
            "SELECT DISTINCT ON (pedido_id) pedido_id, id, count(*) OVER (PARTITION BY pedido_id) \
             FROM gestion.nota WHERE empresa_id = $1 AND pedido_id = ANY($2) AND borrada_en IS NULL \
             ORDER BY pedido_id, creada_en DESC, id DESC",
        )
        .bind(empresa.valor())
        .bind(pedidos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let ultimas: Vec<i64> = cuantas.iter().map(|(_, id, _)| *id).collect();
        let mut notas: HashMap<i64, Nota> = notas_donde(c, empresa, "id", &ultimas)
            .await?
            .into_iter()
            .map(|n| (n.id, n))
            .collect();
        Ok(cuantas
            .into_iter()
            .filter_map(|(pedido, id, n)| {
                notas.remove(&id).map(|ultima| {
                    (
                        pedido,
                        NotasDelPedido {
                            cuantas: contar(n),
                            ultima,
                        },
                    )
                })
            })
            .collect())
    }

    async fn nota(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Nota>, ErrorPersistencia> {
        Ok(notas_donde(c, empresa, "id", &[id]).await?.into_iter().next())
    }

    async fn agregar_nota(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        nueva: &NuevaNota,
    ) -> Result<Nota, ErrorPersistencia> {
        let DatosNota { texto, etiquetas } = &nueva.datos;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO gestion.nota (empresa_id, pedido_id, usuario_id, texto, estado_externo_id, creada_en) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(nueva.pedido)
        .bind(nueva.usuario.valor())
        .bind(texto.as_deref())
        .bind(nueva.estado_externo_id)
        .bind(nueva.creada_en.to_sqlx())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        if !etiquetas.is_empty() {
            sqlx::query(
                "INSERT INTO gestion.nota_etiqueta (empresa_id, nota_id, etiqueta_id) \
                 SELECT $1, $2, e FROM unnest($3::bigint[]) AS e",
            )
            .bind(empresa.valor())
            .bind(id)
            .bind(etiquetas)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        }
        notas_donde(c, empresa, "id", &[id])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| corrupto("la nota recién creada no está"))
    }

    async fn borrar_nota(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE gestion.nota SET borrada_en = $3, borrada_por = $4 \
             WHERE empresa_id = $1 AND id = $2 AND borrada_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(ahora.to_sqlx())
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        Ok(filas == 1)
    }

    async fn etiquetas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        solo_activas: bool,
    ) -> Result<Vec<Etiqueta>, ErrorPersistencia> {
        let filas: Vec<FilaEtiqueta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_ETIQUETA} FROM gestion.etiqueta e \
             WHERE e.empresa_id = $1 AND (e.activa OR NOT $2) ORDER BY e.orden, nucleo.normalizar(e.nombre), e.id"
        )))
        .bind(empresa.valor())
        .bind(solo_activas)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Etiqueta::from).collect())
    }

    async fn etiqueta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Etiqueta>, ErrorPersistencia> {
        etiqueta(c, empresa, id).await
    }

    async fn crear_etiqueta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        datos: &DatosEtiqueta,
    ) -> Result<Etiqueta, ErrorPersistencia> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO gestion.etiqueta (empresa_id, nombre, activa, orden) VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&datos.nombre)
        .bind(datos.activa)
        .bind(datos.orden)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        etiqueta(c, empresa, id)
            .await?
            .ok_or_else(|| corrupto("la etiqueta recién creada no está"))
    }

    async fn editar_etiqueta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosEtiqueta,
    ) -> Result<Option<Etiqueta>, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE gestion.etiqueta SET nombre = $4, activa = $5, orden = $6, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $3",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(version)
        .bind(&datos.nombre)
        .bind(datos.activa)
        .bind(datos.orden)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        if filas == 1 {
            etiqueta(c, empresa, id).await
        } else {
            Ok(None)
        }
    }

    async fn borrar_etiqueta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query("DELETE FROM gestion.etiqueta WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(id)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?
            .rows_affected();
        Ok(filas == 1)
    }

    async fn motivos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        solo_activos: bool,
    ) -> Result<Vec<Motivo>, ErrorPersistencia> {
        let filas: Vec<FilaMotivo> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MOTIVO} FROM gestion.motivo m \
             WHERE m.empresa_id = $1 AND m.proceso = 'confirmacion' AND (m.activo OR NOT $2) \
             ORDER BY m.orden, nucleo.normalizar(m.nombre), m.id"
        )))
        .bind(empresa.valor())
        .bind(solo_activos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Motivo::from).collect())
    }

    async fn motivo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Motivo>, ErrorPersistencia> {
        motivo(c, empresa, id).await
    }

    async fn motivos_activos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        sqlx::query_scalar(
            "SELECT id FROM gestion.motivo WHERE empresa_id = $1 AND proceso = 'confirmacion' AND activo ORDER BY id",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn crear_motivo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        datos: &DatosMotivo,
    ) -> Result<Motivo, ErrorPersistencia> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO gestion.motivo (empresa_id, proceso, nombre, activo, orden) \
             VALUES ($1, 'confirmacion', $2, $3, $4) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&datos.nombre)
        .bind(datos.activo)
        .bind(datos.orden)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        motivo(c, empresa, id)
            .await?
            .ok_or_else(|| corrupto("el motivo recién creado no está"))
    }

    async fn editar_motivo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosMotivo,
    ) -> Result<Option<Motivo>, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE gestion.motivo SET nombre = $4, activo = $5, orden = $6, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $3 AND proceso = 'confirmacion'",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(version)
        .bind(&datos.nombre)
        .bind(datos.activo)
        .bind(datos.orden)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        if filas == 1 {
            motivo(c, empresa, id).await
        } else {
            Ok(None)
        }
    }

    async fn borrar_motivo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query(
            "DELETE FROM gestion.motivo WHERE empresa_id = $1 AND id = $2 AND proceso = 'confirmacion'",
        )
        .bind(empresa.valor())
        .bind(id)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        Ok(filas == 1)
    }

    async fn anticipos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Anticipo>, ErrorPersistencia> {
        let filas: Vec<FilaAnticipo> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_ANTICIPO} FROM gestion.anticipo \
             WHERE empresa_id = $1 AND pedido_id = $2 ORDER BY registrado_en, id"
        )))
        .bind(empresa.valor())
        .bind(pedido)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(Anticipo::try_from).collect()
    }

    async fn anticipo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Anticipo>, ErrorPersistencia> {
        let fila: Option<FilaAnticipo> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_ANTICIPO} FROM gestion.anticipo WHERE empresa_id = $1 AND id = $2"
        )))
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(Anticipo::try_from).transpose()
    }

    async fn registrar_anticipo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
        datos: &DatosAnticipo,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Anticipo, ErrorPersistencia> {
        let fila: FilaAnticipo = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO gestion.anticipo (empresa_id, pedido_id, monto, medio, referencia, comprobante_id, \
                 registrado_por, registrado_en) \
             VALUES ($1, $2, $3, $4::gestion.medio_pago, $5, $6, $7, $8) RETURNING {COLUMNAS_ANTICIPO}"
        )))
        .bind(empresa.valor())
        .bind(pedido)
        .bind(datos.monto)
        .bind(datos.medio.clave())
        .bind(datos.referencia.as_deref())
        .bind(datos.comprobante)
        .bind(por.valor())
        .bind(ahora.to_sqlx())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Anticipo::try_from(fila)
    }

    async fn anular_anticipo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE gestion.anticipo SET anulado_en = $3, anulado_por = $4 \
             WHERE empresa_id = $1 AND id = $2 AND anulado_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(ahora.to_sqlx())
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        Ok(filas == 1)
    }
}
