//! Las consultas del esquema `dropi`: las de las pantallas ([`DropiPg`]) y las del worker (las funciones
//! sueltas, que corren con el alcance `Sistema` de la empresa de la cuenta o, el planificador, `Plataforma`).
//! La RLS limita cada consulta a la empresa del alcance; además, las de empresa filtran por ella.

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use pedidos::api::Fuente;
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use super::traduccion::Lectura;
use crate::aplicacion::puertos::{
    Conciliacion, Conteos, Cuenta, CuentaNueva, EdicionDeCuenta, Ejecucion, EstadoEjecucion, Pais, Prueba,
    RepositorioDropi, Solicitud, Ultimas,
};
use crate::aplicacion::zona_de;
use crate::dominio::calendario::Situacion;
use crate::dominio::{Configuracion, Estrategia};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DropiPg;

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

fn conteo(valor: i32, que: &str) -> Result<u32, ErrorPersistencia> {
    u32::try_from(valor).map_err(|_| corrupto(que))
}

fn a_i32(valor: u32) -> i32 {
    i32::try_from(valor).unwrap_or(i32::MAX)
}

/// Las columnas de la configuración (DRO-02), en el orden de [`FilaConfiguracion`].
const COLUMNAS_CONFIGURACION: &str = "c.nuevos_dia_min, c.nuevos_noche_min, c.cambios_dia_min, c.cambios_noche_min, \
     c.pendientes_dia_min, c.dia_desde, c.dia_hasta";

#[derive(Debug, Clone, Copy, sqlx::FromRow)]
struct FilaConfiguracion {
    nuevos_dia_min: i16,
    nuevos_noche_min: i16,
    cambios_dia_min: i16,
    cambios_noche_min: i16,
    pendientes_dia_min: i16,
    dia_desde: i16,
    dia_hasta: i16,
}

impl TryFrom<FilaConfiguracion> for Configuracion {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaConfiguracion) -> Result<Self, Self::Error> {
        let minutos = |v: i16| u16::try_from(v).map_err(|_| corrupto("minutos de la configuración"));
        let hora = |v: i16| u8::try_from(v).map_err(|_| corrupto("hora de la configuración"));
        Ok(Self {
            nuevos_dia_min: minutos(f.nuevos_dia_min)?,
            nuevos_noche_min: minutos(f.nuevos_noche_min)?,
            cambios_dia_min: minutos(f.cambios_dia_min)?,
            cambios_noche_min: minutos(f.cambios_noche_min)?,
            pendientes_dia_min: minutos(f.pendientes_dia_min)?,
            dia_desde: hora(f.dia_desde)?,
            dia_hasta: hora(f.dia_hasta)?,
        })
    }
}

#[derive(sqlx::FromRow)]
struct FilaCuenta {
    id: i64,
    fuente_id: i64,
    nombre: String,
    pais: String,
    moneda: String,
    zona_horaria: String,
    token_final: String,
    token_rechazado_en: Option<jiff_sqlx::Timestamp>,
    activa: bool,
    #[sqlx(flatten)]
    configuracion: FilaConfiguracion,
    historial_desde: Option<jiff_sqlx::Date>,
    historial_cursor: Option<jiff_sqlx::Date>,
    historial_completo_en: Option<jiff_sqlx::Timestamp>,
    pendientes_en: Option<jiff_sqlx::Timestamp>,
    nuevos_en: Option<jiff_sqlx::Timestamp>,
    cambios_en: Option<jiff_sqlx::Timestamp>,
    conciliacion_en: Option<jiff_sqlx::Timestamp>,
    conciliacion_pendiente: i32,
    detalles_pendientes: i32,
    prueba_en: Option<jiff_sqlx::Timestamp>,
    prueba_ok: Option<bool>,
    prueba_detalle: Option<String>,
    fallos_seguidos: i16,
    pausada_hasta: Option<jiff_sqlx::Timestamp>,
    ultimo_error: Option<String>,
    sincronizando: bool,
    version: i32,
    creado_en: jiff_sqlx::Timestamp,
}

impl TryFrom<FilaCuenta> for Cuenta {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaCuenta) -> Result<Self, Self::Error> {
        let prueba = match (f.prueba_en, f.prueba_ok) {
            (Some(en), Some(ok)) => Some(Prueba {
                en: en.to_jiff(),
                ok,
                detalle: f.prueba_detalle,
            }),
            _ => None,
        };
        Ok(Self {
            id: f.id,
            fuente: f.fuente_id,
            nombre: f.nombre,
            pais: f.pais,
            moneda: f.moneda,
            zona_horaria: f.zona_horaria,
            token_final: f.token_final,
            token_rechazado_en: f.token_rechazado_en.map(|t| t.to_jiff()),
            activa: f.activa,
            configuracion: f.configuracion.try_into()?,
            historial_desde: f.historial_desde.map(|d| d.to_jiff()),
            historial_cursor: f.historial_cursor.map(|d| d.to_jiff()),
            historial_completo_en: f.historial_completo_en.map(|t| t.to_jiff()),
            ultimas: Ultimas {
                pendientes_en: f.pendientes_en.map(|t| t.to_jiff()),
                nuevos_en: f.nuevos_en.map(|t| t.to_jiff()),
                cambios_en: f.cambios_en.map(|t| t.to_jiff()),
                conciliacion_en: f.conciliacion_en.map(|t| t.to_jiff()),
            },
            conciliacion_pendiente: conteo(f.conciliacion_pendiente, "días de conciliación")?,
            detalles_pendientes: conteo(f.detalles_pendientes, "detalles pendientes")?,
            prueba,
            fallos_seguidos: u16::try_from(f.fallos_seguidos).map_err(|_| corrupto("fallos seguidos"))?,
            pausada_hasta: f.pausada_hasta.map(|t| t.to_jiff()),
            ultimo_error: f.ultimo_error,
            sincronizando: f.sincronizando,
            version: f.version,
            creado_en: f.creado_en.to_jiff(),
        })
    }
}

/// `filtro`: un texto fijo del código, nunca datos (van como parámetros).
fn consulta_de_cuentas(filtro: &'static str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!(
        "SELECT c.id, c.fuente_id, c.nombre, c.pais, p.moneda, p.zona_horaria, c.token_final, c.token_rechazado_en, \
                c.activa, \
                {COLUMNAS_CONFIGURACION}, c.historial_desde, c.historial_cursor, c.historial_completo_en, \
                c.pendientes_en, c.nuevos_en, c.cambios_en, c.conciliacion_en, \
                cardinality(c.conciliacion_dias) AS conciliacion_pendiente, c.detalles_pendientes, \
                c.prueba_en, c.prueba_ok, c.prueba_detalle, c.fallos_seguidos, c.pausada_hasta, c.ultimo_error, \
                EXISTS (SELECT 1 FROM dropi.ejecucion e WHERE e.cuenta_id = c.id AND e.estado = 'en_curso') AS sincronizando, \
                c.version, c.creado_en \
         FROM dropi.cuenta c JOIN dropi.pais p ON p.codigo = c.pais \
         WHERE c.empresa_id = $1 {filtro} \
         ORDER BY nucleo.normalizar(c.nombre), c.id"
    ))
}

#[derive(sqlx::FromRow)]
struct FilaEjecucion {
    id: i64,
    cuenta_id: i64,
    estrategias: Vec<String>,
    solicitada: bool,
    estado: String,
    iniciada_en: jiff_sqlx::Timestamp,
    terminada_en: Option<jiff_sqlx::Timestamp>,
    peticiones: i32,
    pedidos_recibidos: i32,
    pedidos_nuevos: i32,
    pedidos_actualizados: i32,
    pedidos_retirados: i32,
    cambios_de_grupo: i32,
    esperas_por_limite: i32,
    error: Option<String>,
}

impl TryFrom<FilaEjecucion> for Ejecucion {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaEjecucion) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            cuenta: f.cuenta_id,
            estrategias: f
                .estrategias
                .iter()
                .map(|e| Estrategia::desde_clave(e).ok_or_else(|| corrupto("estrategia")))
                .collect::<Result<_, _>>()?,
            solicitada: f.solicitada,
            estado: EstadoEjecucion::desde_clave(&f.estado).ok_or_else(|| corrupto("estado de ejecución"))?,
            iniciada_en: f.iniciada_en.to_jiff(),
            terminada_en: f.terminada_en.map(|t| t.to_jiff()),
            conteos: Conteos {
                peticiones: conteo(f.peticiones, "peticiones")?,
                pedidos_recibidos: conteo(f.pedidos_recibidos, "pedidos recibidos")?,
                pedidos_nuevos: conteo(f.pedidos_nuevos, "pedidos nuevos")?,
                pedidos_actualizados: conteo(f.pedidos_actualizados, "pedidos actualizados")?,
                pedidos_retirados: conteo(f.pedidos_retirados, "pedidos retirados")?,
                cambios_de_grupo: conteo(f.cambios_de_grupo, "cambios de grupo")?,
                esperas_por_limite: conteo(f.esperas_por_limite, "esperas")?,
            },
            error: f.error,
        })
    }
}

#[derive(sqlx::FromRow)]
struct FilaConciliacion {
    cuenta_id: i64,
    dia: jiff_sqlx::Date,
    en_dropi: i32,
    guardados: i32,
    nuevos: i32,
    actualizados: i32,
    retirados: i32,
    revisado_en: jiff_sqlx::Timestamp,
}

#[async_trait]
impl RepositorioDropi<UnidadDeTrabajo> for DropiPg {
    async fn paises(&self, c: &mut UnidadDeTrabajo) -> Result<Vec<Pais>, ErrorPersistencia> {
        let filas: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT codigo, nombre, moneda, zona_horaria FROM dropi.pais WHERE activo ORDER BY nombre",
        )
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|(codigo, nombre, moneda, zona_horaria)| Pais {
                codigo,
                nombre,
                moneda,
                zona_horaria,
            })
            .collect())
    }

    async fn cuentas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Cuenta>, ErrorPersistencia> {
        let filas: Vec<FilaCuenta> = sqlx::query_as(consulta_de_cuentas(""))
            .bind(empresa.valor())
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        filas.into_iter().map(TryInto::try_into).collect()
    }

    async fn cuenta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Cuenta>, ErrorPersistencia> {
        let fila: Option<FilaCuenta> = sqlx::query_as(consulta_de_cuentas("AND c.id = $2"))
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        fila.map(TryInto::try_into).transpose()
    }

    async fn nuevo_id(&self, c: &mut UnidadDeTrabajo) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar("SELECT nextval(pg_get_serial_sequence('dropi.cuenta', 'id'))")
            .fetch_one(c.conexion())
            .await
            .map_err(a_error_persistencia)
    }

    async fn crear(&self, c: &mut UnidadDeTrabajo, cuenta: &CuentaNueva) -> Result<(), ErrorPersistencia> {
        let fuente = pedidos::api::crear_fuente(c, cuenta.empresa, &cuenta.nombre, &cuenta.pais).await?;
        let k = cuenta.configuracion;
        sqlx::query(
            "INSERT INTO dropi.cuenta (id, empresa_id, fuente_id, pais, nombre, token_cifrado, token_clave_version, \
                                       token_final, nuevos_dia_min, nuevos_noche_min, cambios_dia_min, cambios_noche_min, \
                                       pendientes_dia_min, dia_desde, dia_hasta, historial_desde, historial_ya, \
                                       actualizado_por, completa_desde) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $16 IS NOT NULL, $17, $18)",
        )
        .bind(cuenta.id)
        .bind(cuenta.empresa.valor())
        .bind(fuente)
        .bind(&cuenta.pais)
        .bind(&cuenta.nombre)
        .bind(&cuenta.token.bytes)
        .bind(cuenta.token.version)
        .bind(&cuenta.token.final_visible)
        .bind(i16::try_from(k.nuevos_dia_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.nuevos_noche_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.cambios_dia_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.cambios_noche_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.pendientes_dia_min).unwrap_or(i16::MAX))
        .bind(i16::from(k.dia_desde))
        .bind(i16::from(k.dia_hasta))
        .bind(cuenta.historial_desde.map(ToSqlx::to_sqlx))
        .bind(cuenta.autor.valor())
        .bind(cuenta.hoy.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn editar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        e: &EdicionDeCuenta,
    ) -> Result<bool, ErrorPersistencia> {
        let k = e.configuracion;
        let fuente: Option<i64> = sqlx::query_scalar(
            "UPDATE dropi.cuenta SET \
                nombre = $4, activa = $5, nuevos_dia_min = $6, nuevos_noche_min = $7, cambios_dia_min = $8, \
                cambios_noche_min = $9, pendientes_dia_min = $10, dia_desde = $11, dia_hasta = $12, \
                historial_ya = historial_ya OR (historial_desde IS NULL AND $13::date IS NOT NULL), \
                historial_completo_en = CASE WHEN $13::date IS DISTINCT FROM historial_desde THEN NULL \
                                             ELSE historial_completo_en END, \
                historial_desde = $13, \
                token_cifrado = coalesce($14, token_cifrado), \
                token_clave_version = coalesce($15, token_clave_version), \
                token_final = coalesce($16, token_final), \
                token_rechazado_en = CASE WHEN $14::bytea IS NULL THEN token_rechazado_en END, \
                prueba_en = CASE WHEN $14::bytea IS NULL THEN prueba_en END, \
                prueba_ok = CASE WHEN $14::bytea IS NULL THEN prueba_ok END, \
                prueba_detalle = CASE WHEN $14::bytea IS NULL THEN prueba_detalle END, \
                fallos_seguidos = 0, pausada_hasta = NULL, \
                actualizado_por = $17, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $3 \
             RETURNING fuente_id",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(version)
        .bind(&e.nombre)
        .bind(e.activa)
        .bind(i16::try_from(k.nuevos_dia_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.nuevos_noche_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.cambios_dia_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.cambios_noche_min).unwrap_or(i16::MAX))
        .bind(i16::try_from(k.pendientes_dia_min).unwrap_or(i16::MAX))
        .bind(i16::from(k.dia_desde))
        .bind(i16::from(k.dia_hasta))
        .bind(e.historial_desde.map(ToSqlx::to_sqlx))
        .bind(e.token.as_ref().map(|t| t.bytes.clone()))
        .bind(e.token.as_ref().map(|t| t.version))
        .bind(e.token.as_ref().map(|t| t.final_visible.clone()))
        .bind(e.autor.valor())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let Some(fuente) = fuente else {
            return Ok(false);
        };
        pedidos::api::renombrar_fuente(c, empresa, fuente, &e.nombre).await?;
        Ok(true)
    }

    async fn solicitar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cuenta: i64,
        solicitud: &Solicitud,
    ) -> Result<(), ErrorPersistencia> {
        let consulta = match solicitud {
            Solicitud::Traer(momento) => sqlx::query(
                "UPDATE dropi.cuenta SET forzada_en = greatest(forzada_en, $3) WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(cuenta)
            .bind(momento.to_sqlx()),
            Solicitud::Conciliar(dias) => sqlx::query(
                "UPDATE dropi.cuenta SET conciliacion_dias = $3 WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(cuenta)
            .bind(dias.iter().map(|d| d.to_sqlx()).collect::<Vec<_>>()),
            Solicitud::RecargarHistorial => sqlx::query(
                "UPDATE dropi.cuenta SET historial_cursor = NULL, historial_ya = true, historial_completo_en = NULL \
                 WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(cuenta),
        };
        consulta
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn ubicar_pedido(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Option<(i64, i64)>, ErrorPersistencia> {
        let Some((fuente, id_dropi)) = pedidos::api::ubicar(c, empresa, pedido).await? else {
            return Ok(None);
        };
        let cuenta: Option<i64> =
            sqlx::query_scalar("SELECT id FROM dropi.cuenta WHERE empresa_id = $1 AND fuente_id = $2")
                .bind(empresa.valor())
                .bind(fuente)
                .fetch_optional(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        Ok(cuenta.map(|cuenta| (cuenta, id_dropi)))
    }

    async fn pedir_refresco(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cuenta: i64,
        id_dropi: i64,
        autor: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "INSERT INTO dropi.refresco (empresa_id, cuenta_id, id_dropi, solicitado_por) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (cuenta_id, id_dropi) DO UPDATE \
               SET solicitado_por = EXCLUDED.solicitado_por, solicitado_en = now()",
        )
        .bind(empresa.valor())
        .bind(cuenta)
        .bind(id_dropi)
        .bind(autor.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn ejecuciones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cuenta: Option<i64>,
        limite: u32,
    ) -> Result<Vec<Ejecucion>, ErrorPersistencia> {
        let filas: Vec<FilaEjecucion> = sqlx::query_as(
            "SELECT id, cuenta_id, estrategias, solicitada, estado::text AS estado, iniciada_en, terminada_en, \
                    peticiones, pedidos_recibidos, pedidos_nuevos, pedidos_actualizados, pedidos_retirados, \
                    cambios_de_grupo, esperas_por_limite, error \
             FROM dropi.ejecucion \
             WHERE empresa_id = $1 AND ($2::bigint IS NULL OR cuenta_id = $2) \
             ORDER BY iniciada_en DESC, id DESC LIMIT $3",
        )
        .bind(empresa.valor())
        .bind(cuenta)
        .bind(i64::from(limite))
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(TryInto::try_into).collect()
    }

    async fn conciliaciones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        desde: Date,
    ) -> Result<Vec<Conciliacion>, ErrorPersistencia> {
        let filas: Vec<FilaConciliacion> = sqlx::query_as(
            "SELECT cuenta_id, dia, en_dropi, guardados, nuevos, actualizados, retirados, revisado_en \
             FROM dropi.conciliacion WHERE empresa_id = $1 AND dia >= $2 ORDER BY dia DESC, cuenta_id",
        )
        .bind(empresa.valor())
        .bind(desde.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(Conciliacion {
                    cuenta: f.cuenta_id,
                    dia: f.dia.to_jiff(),
                    en_dropi: conteo(f.en_dropi, "en Dropi")?,
                    guardados: conteo(f.guardados, "guardados")?,
                    nuevos: conteo(f.nuevos, "nuevos")?,
                    actualizados: conteo(f.actualizados, "actualizados")?,
                    retirados: conteo(f.retirados, "retirados")?,
                    revisado_en: f.revisado_en.to_jiff(),
                })
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------------------
// Lo que usa el worker
// ---------------------------------------------------------------------------------------------------------

/// Una cuenta con todo lo que necesita una vuelta: su token cifrado, su país y en qué va cada estrategia.
#[derive(sqlx::FromRow)]
pub(crate) struct CuentaDeTrabajo {
    pub(crate) id: i64,
    pub(crate) empresa_id: i64,
    pub(crate) fuente_id: i64,
    pub(crate) nombre: String,
    pub(crate) activa: bool,
    pub(crate) token_cifrado: Vec<u8>,
    pub(crate) token_clave_version: i16,
    token_rechazado_en: Option<jiff_sqlx::Timestamp>,
    pausada_hasta: Option<jiff_sqlx::Timestamp>,
    pub(crate) fallos_seguidos: i16,
    #[sqlx(flatten)]
    configuracion: FilaConfiguracion,
    forzada_en: Option<jiff_sqlx::Timestamp>,
    pendientes_en: Option<jiff_sqlx::Timestamp>,
    nuevos_en: Option<jiff_sqlx::Timestamp>,
    cambios_en: Option<jiff_sqlx::Timestamp>,
    conciliacion_en: Option<jiff_sqlx::Timestamp>,
    conciliacion_dias: Vec<jiff_sqlx::Date>,
    conciliacion_cursor: Option<jiff_sqlx::Date>,
    historial_desde: Option<jiff_sqlx::Date>,
    historial_cursor: Option<jiff_sqlx::Date>,
    historial_ya: bool,
    refrescos: bool,
    detalle_en: Option<jiff_sqlx::Timestamp>,
    detalles_pendientes: i32,
    pub(crate) moneda: String,
    decimales: i16,
    zona_horaria: String,
    prefijo_telefono: String,
    digitos_celular: i16,
    pub(crate) url_api: String,
}

impl std::fmt::Debug for CuentaDeTrabajo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CuentaDeTrabajo")
            .field("id", &self.id)
            .field("empresa_id", &self.empresa_id)
            .finish_non_exhaustive()
    }
}

impl CuentaDeTrabajo {
    pub(crate) fn empresa(&self) -> IdEmpresa {
        IdEmpresa::nuevo(self.empresa_id)
    }

    /// Por qué no sincroniza ahora (`None`: sí sincroniza).
    pub(crate) fn detenida(&self, ahora: Timestamp) -> Option<&'static str> {
        if !self.activa {
            Some("desactivada")
        } else if self.token_rechazado_en.is_some() {
            Some("token rechazado")
        } else if self.pausada_hasta.is_some_and(|p| p.to_jiff() > ahora) {
            Some("en pausa")
        } else {
            None
        }
    }

    pub(crate) fn situacion(&self) -> Result<Situacion, ErrorPersistencia> {
        let ts = |t: Option<jiff_sqlx::Timestamp>| t.map(|t| t.to_jiff());
        let desde = self.historial_desde.map(|d| d.to_jiff());
        let cursor = self.historial_cursor.map(|d| d.to_jiff());
        Ok(Situacion {
            configuracion: Configuracion::try_from(self.configuracion)?,
            zona: self.zona(),
            forzada_en: ts(self.forzada_en),
            nuevos_en: ts(self.nuevos_en),
            cambios_en: ts(self.cambios_en),
            pendientes_en: ts(self.pendientes_en),
            conciliacion_en: ts(self.conciliacion_en),
            conciliacion_empezada: !self.conciliacion_dias.is_empty(),
            historial_pendiente: desde.is_some_and(|d| cursor.is_none_or(|c| c >= d)),
            historial_ya: self.historial_ya,
            refrescos: self.refrescos,
            detalle_en: ts(self.detalle_en),
            detalles_pendientes: self.detalles_pendientes > 0,
        })
    }

    pub(crate) fn zona(&self) -> jiff::tz::TimeZone {
        zona_de(&self.zona_horaria)
    }

    pub(crate) fn lectura(&self) -> Lectura {
        Lectura {
            zona: self.zona(),
            decimales: u8::try_from(self.decimales).unwrap_or(0),
            prefijo_telefono: self.prefijo_telefono.clone(),
            digitos_celular: usize::try_from(self.digitos_celular).unwrap_or(10),
        }
    }

    pub(crate) fn fuente(&self) -> Fuente {
        Fuente {
            empresa: self.empresa(),
            id: self.fuente_id,
            moneda: self.moneda.clone(),
            zona: self.zona(),
        }
    }

    pub(crate) fn conciliacion_dias(&self) -> Vec<Date> {
        self.conciliacion_dias.iter().map(|d| d.to_jiff()).collect()
    }

    pub(crate) fn conciliacion_cursor(&self) -> Option<Date> {
        self.conciliacion_cursor.map(|d| d.to_jiff())
    }

    pub(crate) fn historial(&self) -> (Option<Date>, Option<Date>) {
        (
            self.historial_desde.map(|d| d.to_jiff()),
            self.historial_cursor.map(|d| d.to_jiff()),
        )
    }
}

/// `filtro`: un texto fijo del código, nunca datos (van como parámetros).
fn consulta_de_trabajo(filtro: &'static str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!(
        "SELECT c.id, c.empresa_id, c.fuente_id, c.nombre, c.activa, c.token_cifrado, c.token_clave_version, \
                c.token_rechazado_en, c.pausada_hasta, c.fallos_seguidos, {COLUMNAS_CONFIGURACION}, c.forzada_en, \
                c.pendientes_en, c.nuevos_en, c.cambios_en, c.conciliacion_en, c.conciliacion_dias, \
                c.conciliacion_cursor, c.historial_desde, c.historial_cursor, c.historial_ya, \
                EXISTS (SELECT 1 FROM dropi.refresco r WHERE r.cuenta_id = c.id) AS refrescos, \
                c.detalle_en, c.detalles_pendientes, \
                p.moneda, p.decimales, p.zona_horaria, p.prefijo_telefono, p.digitos_celular, p.url_api \
         FROM dropi.cuenta c JOIN dropi.pais p ON p.codigo = c.pais \
         WHERE {filtro} ORDER BY c.id"
    ))
}

pub(crate) async fn cuenta_de_trabajo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    cuenta: i64,
) -> Result<Option<CuentaDeTrabajo>, ErrorPersistencia> {
    sqlx::query_as(consulta_de_trabajo("c.empresa_id = $1 AND c.id = $2"))
        .bind(empresa.valor())
        .bind(cuenta)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)
}

/// Las cuentas que sincronizan (de todas las empresas: alcance `Plataforma`). La pausa se mide con el reloj
/// del worker, el mismo que la fija.
pub(crate) async fn cuentas_activas(
    c: &mut UnidadDeTrabajo,
    ahora: Timestamp,
) -> Result<Vec<CuentaDeTrabajo>, ErrorPersistencia> {
    sqlx::query_as(consulta_de_trabajo(
        "c.activa AND c.token_rechazado_en IS NULL AND (c.pausada_hasta IS NULL OR c.pausada_hasta <= $1)",
    ))
    .bind(ahora.to_sqlx())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

/// Hace cuánto pidió algo a Dropi por última vez (al terminar su última vuelta; si quedó en curso, ahora),
/// si fue en la última hora. Se mide con el reloj de la base, el mismo que anota las vueltas.
pub(crate) async fn actividad_reciente(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
) -> Result<Option<Duration>, ErrorPersistencia> {
    let milisegundos: Option<i64> = sqlx::query_scalar(
        "SELECT (extract(epoch FROM now() - max(coalesce(terminada_en, now()))) * 1000)::bigint \
         FROM dropi.ejecucion WHERE cuenta_id = $1 AND iniciada_en > now() - interval '1 hour'",
    )
    .bind(cuenta)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(milisegundos.map(|ms| Duration::from_millis(u64::try_from(ms).unwrap_or(0))))
}

const ERROR_ABANDONADA: &str = "El worker se detuvo antes de terminar.";

/// Empieza una vuelta. Las que quedaron en curso de esta cuenta son de un worker que se detuvo: una cuenta
/// corre una sola vuelta a la vez.
pub(crate) async fn iniciar_ejecucion(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    cuenta: i64,
    estrategias: &[Estrategia],
    solicitada: bool,
) -> Result<i64, ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.ejecucion SET estado = 'fallida', terminada_en = now(), error = $2 \
         WHERE cuenta_id = $1 AND estado = 'en_curso'",
    )
    .bind(cuenta)
    .bind(ERROR_ABANDONADA)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    sqlx::query_scalar(
        "INSERT INTO dropi.ejecucion (empresa_id, cuenta_id, estrategias, solicitada) VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(empresa.valor())
    .bind(cuenta)
    .bind(estrategias.iter().map(|e| e.clave()).collect::<Vec<_>>())
    .bind(solicitada)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

pub(crate) async fn terminar_ejecucion(
    c: &mut UnidadDeTrabajo,
    id: i64,
    estado: EstadoEjecucion,
    conteos: &Conteos,
    error: Option<&str>,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.ejecucion SET estado = $2::text::dropi.estado_ejecucion, terminada_en = now(), \
            peticiones = $3, pedidos_recibidos = $4, pedidos_nuevos = $5, pedidos_actualizados = $6, \
            pedidos_retirados = $7, cambios_de_grupo = $8, esperas_por_limite = $9, error = $10 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(estado.clave())
    .bind(a_i32(conteos.peticiones))
    .bind(a_i32(conteos.pedidos_recibidos))
    .bind(a_i32(conteos.pedidos_nuevos))
    .bind(a_i32(conteos.pedidos_actualizados))
    .bind(a_i32(conteos.pedidos_retirados))
    .bind(a_i32(conteos.cambios_de_grupo))
    .bind(a_i32(conteos.esperas_por_limite))
    .bind(error.map(|e| e.chars().take(1000).collect::<String>()))
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Anota cuándo empezó la última pasada completa de una estrategia (pendientes, nuevos o cambios).
pub(crate) async fn anotar_estrategia(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    estrategia: Estrategia,
    momento: Timestamp,
) -> Result<(), ErrorPersistencia> {
    let columna = match estrategia {
        Estrategia::Pendientes => "pendientes_en",
        Estrategia::Nuevos => "nuevos_en",
        Estrategia::Cambios => "cambios_en",
        Estrategia::Conciliacion => "conciliacion_en",
        Estrategia::Detalle => "detalle_en",
        Estrategia::Pedidos | Estrategia::Historial => return Ok(()),
    };
    // `columna` sale del `match` de arriba: nunca de datos.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE dropi.cuenta SET {columna} = $2 WHERE id = $1"
    )))
    .bind(cuenta)
    .bind(momento.to_sqlx())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// DIN-03 · Cuántos pedidos de la cuenta necesitan el pedido completo (lo cuenta `pedidos` al terminar cada vuelta):
/// con más de cero, el planificador programa la estrategia «detalle».
pub(crate) async fn anotar_detalles_pendientes(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    pendientes: u32,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.cuenta SET detalles_pendientes = $2 WHERE id = $1 AND detalles_pendientes <> $2",
    )
    .bind(cuenta)
    .bind(i32::try_from(pendientes).unwrap_or(i32::MAX))
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Los días que le faltan a la conciliación en curso y dónde sigue la rotación.
pub(crate) async fn fijar_conciliacion(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    dias: &[Date],
    cursor: Option<Date>,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.cuenta SET conciliacion_dias = $2, conciliacion_cursor = coalesce($3, conciliacion_cursor) \
         WHERE id = $1",
    )
    .bind(cuenta)
    .bind(dias.iter().map(|d| d.to_sqlx()).collect::<Vec<_>>())
    .bind(cursor.map(ToSqlx::to_sqlx))
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

pub(crate) async fn guardar_conciliacion(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    k: &Conciliacion,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "INSERT INTO dropi.conciliacion (empresa_id, cuenta_id, dia, en_dropi, guardados, nuevos, actualizados, retirados) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (cuenta_id, dia) DO UPDATE SET en_dropi = EXCLUDED.en_dropi, guardados = EXCLUDED.guardados, \
            nuevos = EXCLUDED.nuevos, actualizados = EXCLUDED.actualizados, retirados = EXCLUDED.retirados, \
            revisado_en = now()",
    )
    .bind(empresa.valor())
    .bind(k.cuenta)
    .bind(k.dia.to_sqlx())
    .bind(a_i32(k.en_dropi))
    .bind(a_i32(k.guardados))
    .bind(a_i32(k.nuevos))
    .bind(a_i32(k.actualizados))
    .bind(a_i32(k.retirados))
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// El historial va por `cursor` (el siguiente día que trae): los de después ya están todos. `completo`: ya llegó a su
/// fecha.
pub(crate) async fn avanzar_historial(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    cursor: Date,
    completo: bool,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.cuenta SET historial_cursor = $2::date, completa_desde = least(completa_desde, $2::date + 1), \
            historial_ya = historial_ya AND NOT $3, \
            historial_completo_en = CASE WHEN $3 THEN now() ELSE historial_completo_en END \
         WHERE id = $1",
    )
    .bind(cuenta)
    .bind(cursor.to_sqlx())
    .bind(completo)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Los siguientes pedidos por traer uno por uno, hasta `cuantos`: primero los que pidió una persona y luego los
/// que dejó el sistema para verificar (`solicitado_por` vacío), cada grupo por orden de llegada.
pub(crate) async fn refrescos(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    cuantos: i64,
) -> Result<Vec<i64>, ErrorPersistencia> {
    sqlx::query_scalar(
        "SELECT id_dropi FROM dropi.refresco WHERE cuenta_id = $1 \
         ORDER BY solicitado_por IS NULL, solicitado_en, id_dropi LIMIT $2",
    )
    .bind(cuenta)
    .bind(cuantos)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

/// Deja pedidos para que la siguiente vuelta los pregunte a Dropi uno por uno (sin autor: los pide el sistema).
/// Si alguno ya estaba en la lista, queda como estaba.
pub(crate) async fn verificar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    cuenta: i64,
    ids_dropi: &[i64],
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "INSERT INTO dropi.refresco (empresa_id, cuenta_id, id_dropi) SELECT $1, $2, unnest($3::bigint[]) \
         ON CONFLICT (cuenta_id, id_dropi) DO NOTHING",
    )
    .bind(empresa.valor())
    .bind(cuenta)
    .bind(ids_dropi)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

pub(crate) async fn quitar_refresco(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    id_dropi: i64,
) -> Result<(), ErrorPersistencia> {
    sqlx::query("DELETE FROM dropi.refresco WHERE cuenta_id = $1 AND id_dropi = $2")
        .bind(cuenta)
        .bind(id_dropi)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(())
}

/// Una vuelta correcta: la cuenta vuelve a cero fallas.
pub(crate) async fn anotar_exito(c: &mut UnidadDeTrabajo, cuenta: i64) -> Result<(), ErrorPersistencia> {
    sqlx::query("UPDATE dropi.cuenta SET fallos_seguidos = 0, ultimo_error = NULL WHERE id = $1")
        .bind(cuenta)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(())
}

/// Una vuelta fallida: cuántas van seguidas y, si toca, la pausa (DRO-11).
pub(crate) async fn anotar_falla(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    fallos_seguidos: u16,
    pausada_hasta: Option<Timestamp>,
    error: &str,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.cuenta SET fallos_seguidos = $2, pausada_hasta = coalesce($3, pausada_hasta), ultimo_error = $4 \
         WHERE id = $1",
    )
    .bind(cuenta)
    .bind(i16::try_from(fallos_seguidos).unwrap_or(i16::MAX))
    .bind(pausada_hasta.map(ToSqlx::to_sqlx))
    .bind(error.chars().take(500).collect::<String>())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Dropi rechazó el token: la cuenta no sincroniza hasta que le pongan otro (DRO-11).
pub(crate) async fn anotar_token_rechazado(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    error: &str,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.cuenta SET token_rechazado_en = now(), ultimo_error = $2, fallos_seguidos = 0 WHERE id = $1",
    )
    .bind(cuenta)
    .bind(error.chars().take(500).collect::<String>())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// El resultado de la prueba del token (DRO-14). Si funciona, se olvida un rechazo anterior.
pub(crate) async fn anotar_prueba(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    ok: bool,
    rechazado: bool,
    detalle: &str,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "UPDATE dropi.cuenta SET prueba_en = now(), prueba_ok = $2, prueba_detalle = $4, \
            token_rechazado_en = CASE WHEN $2 THEN NULL WHEN $3 THEN coalesce(token_rechazado_en, now()) \
                                      ELSE token_rechazado_en END \
         WHERE id = $1",
    )
    .bind(cuenta)
    .bind(ok)
    .bind(rechazado)
    .bind(detalle.chars().take(300).collect::<String>())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Las vueltas que llevan más de 15 minutos en curso son de un worker que se detuvo (alcance `Plataforma`).
pub(crate) async fn cerrar_abandonadas(c: &mut UnidadDeTrabajo) -> Result<u64, ErrorPersistencia> {
    let r = sqlx::query(
        "UPDATE dropi.ejecucion SET estado = 'fallida', terminada_en = now(), error = $1 \
         WHERE estado = 'en_curso' AND iniciada_en < now() - interval '15 minutes'",
    )
    .bind(ERROR_ABANDONADA)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(r.rows_affected())
}

/// La moneda de cada país, también de los que ya no están activos (sus pedidos siguen).
pub(crate) async fn monedas(c: &mut UnidadDeTrabajo) -> Result<HashMap<String, String>, ErrorPersistencia> {
    let filas: Vec<(String, String)> = sqlx::query_as("SELECT codigo, moneda FROM dropi.pais")
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().collect())
}

pub(crate) async fn completas_desde(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<HashMap<i64, Date>, ErrorPersistencia> {
    let filas: Vec<(i64, jiff_sqlx::Date)> =
        sqlx::query_as("SELECT fuente_id, completa_desde FROM dropi.cuenta WHERE empresa_id = $1")
            .bind(empresa.valor())
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(fuente, desde)| (fuente, desde.to_jiff()))
        .collect())
}

/// Mantenimiento: las ejecuciones de hace más de 30 días y los refrescos que nadie atendió en 7.
pub(crate) async fn limpiar(c: &mut UnidadDeTrabajo) -> Result<u64, ErrorPersistencia> {
    let ejecuciones =
        sqlx::query("DELETE FROM dropi.ejecucion WHERE iniciada_en < now() - interval '30 days'")
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?
            .rows_affected();
    let refrescos = sqlx::query("DELETE FROM dropi.refresco WHERE solicitado_en < now() - interval '7 days'")
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
    Ok(ejecuciones + refrescos)
}

#[derive(sqlx::FromRow)]
struct FilaEstadoDeCuenta {
    empresa_id: i64,
    id: i64,
    nombre: String,
    activa: bool,
    token_rechazado_en: Option<jiff_sqlx::Timestamp>,
    pausada_hasta: Option<jiff_sqlx::Timestamp>,
    fallos_seguidos: i16,
    ultimo_error: Option<String>,
    ultima_vuelta: Option<jiff_sqlx::Timestamp>,
    historial_completo: bool,
    creado_en: jiff_sqlx::Timestamp,
}

/// Las cuentas de todas las empresas con su última vuelta buena (alcance `Plataforma`, OPS-03).
pub(crate) async fn estado_de_las_cuentas(
    c: &mut UnidadDeTrabajo,
) -> Result<Vec<crate::api::EstadoDeCuenta>, ErrorPersistencia> {
    let filas: Vec<FilaEstadoDeCuenta> = sqlx::query_as(
        "SELECT c.empresa_id, c.id, c.nombre, c.activa, c.token_rechazado_en, c.pausada_hasta, c.fallos_seguidos, \
                c.ultimo_error, c.historial_completo_en IS NOT NULL AS historial_completo, c.creado_en, \
                (SELECT max(e.terminada_en) FROM dropi.ejecucion e \
                 WHERE e.cuenta_id = c.id AND e.estado IN ('exitosa', 'parcial')) AS ultima_vuelta \
         FROM dropi.cuenta c ORDER BY c.empresa_id, nucleo.normalizar(c.nombre)",
    )
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|f| crate::api::EstadoDeCuenta {
            empresa: IdEmpresa::nuevo(f.empresa_id),
            id: f.id,
            nombre: f.nombre,
            activa: f.activa,
            token_rechazado_en: f.token_rechazado_en.map(|t| t.to_jiff()),
            pausada_hasta: f.pausada_hasta.map(|t| t.to_jiff()),
            fallos_seguidos: f.fallos_seguidos,
            ultimo_error: f.ultimo_error,
            ultima_vuelta: f.ultima_vuelta.map(|t| t.to_jiff()),
            historial_completo: f.historial_completo,
            creada_en: f.creado_en.to_jiff(),
        })
        .collect())
}

/// Los tokens cifrados con una clave que no es la actual (para rotarla).
pub(crate) async fn tokens_por_rotar(
    c: &mut UnidadDeTrabajo,
    version_actual: i16,
) -> Result<Vec<(i64, i64, Vec<u8>, i16)>, ErrorPersistencia> {
    sqlx::query_as(
        "SELECT id, empresa_id, token_cifrado, token_clave_version FROM dropi.cuenta \
         WHERE token_clave_version <> $1 ORDER BY id FOR UPDATE",
    )
    .bind(version_actual)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

pub(crate) async fn guardar_token_rotado(
    c: &mut UnidadDeTrabajo,
    cuenta: i64,
    cifrado: &[u8],
    version: i16,
) -> Result<(), ErrorPersistencia> {
    sqlx::query("UPDATE dropi.cuenta SET token_cifrado = $2, token_clave_version = $3 WHERE id = $1")
        .bind(cuenta)
        .bind(cifrado)
        .bind(version)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(())
}
