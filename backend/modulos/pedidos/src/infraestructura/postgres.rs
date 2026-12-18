//! Las consultas de las pantallas de pedidos (esquema `pedidos`). La RLS limita cada consulta a la empresa
//! del alcance; además, toda consulta filtra por empresa (defensa en profundidad).

use async_trait::async_trait;
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::postgres::{PgArguments, Postgres};
use sqlx::{Arguments, Encode, Type};

use crate::aplicacion::puertos::{
    CambioDeGrupo, Cursor, DatosDelCliente, EstadoExterno, FichaPedido, FiltroDeLista, HistorialDelCliente,
    LineaDelPedido, PedidoResumen, ProductoSinCatalogo, RepositorioPedidos, Tienda, Valores,
};
use crate::dominio::Grupo;

/// Cuántos productos sin catálogo se muestran (los que más pedidos tienen).
const LIMITE_SIN_CATALOGO: i64 = 300;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PedidosPg;

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

fn grupo(clave: &str) -> Result<Grupo, ErrorPersistencia> {
    Grupo::desde_clave(clave).ok_or_else(|| corrupto("grupo de estado"))
}

fn conteo(valor: i64, que: &str) -> Result<u32, ErrorPersistencia> {
    u32::try_from(valor).map_err(|_| corrupto(que))
}

/// Las columnas de un pedido en una lista (`p`: el pedido, `f`: su fuente, `e`: su estado).
const COLUMNAS_RESUMEN: &str = "p.id, p.id_externo, f.nombre AS fuente, p.creado_en_origen AS creado_en, \
     p.fecha_creacion AS fecha, e.nombre AS estado, p.grupo::text AS grupo, p.departamento, p.ciudad, \
     p.transportadora, p.guia, p.resumen_productos AS productos, p.unidades::bigint AS unidades, \
     p.nombre_cliente, p.telefono, p.direccion, p.notas_origen AS notas, p.moneda, p.total::bigint AS total, \
     p.flete::bigint AS flete";

const DESDE_PEDIDO: &str = "FROM pedidos.pedido p \
     JOIN pedidos.fuente f ON f.empresa_id = p.empresa_id AND f.id = p.fuente_id \
     JOIN pedidos.estado_externo e ON e.empresa_id = p.empresa_id AND e.id = p.estado_externo_id";

#[derive(sqlx::FromRow)]
struct FilaResumen {
    id: i64,
    id_externo: i64,
    fuente: String,
    creado_en: jiff_sqlx::Timestamp,
    fecha: jiff_sqlx::Date,
    estado: String,
    grupo: String,
    departamento: String,
    ciudad: String,
    transportadora: String,
    guia: Option<String>,
    productos: String,
    unidades: i64,
    nombre_cliente: String,
    telefono: String,
    direccion: String,
    notas: Option<String>,
    moneda: String,
    total: i64,
    flete: i64,
}

impl TryFrom<FilaResumen> for PedidoResumen {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaResumen) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            id_externo: f.id_externo,
            fuente: f.fuente,
            creado_en: f.creado_en.to_jiff(),
            fecha: f.fecha.to_jiff(),
            estado: f.estado,
            grupo: grupo(&f.grupo)?,
            departamento: f.departamento,
            ciudad: f.ciudad,
            transportadora: f.transportadora,
            guia: f.guia,
            productos: f.productos,
            unidades: conteo(f.unidades, "unidades")?,
            cliente: Some(DatosDelCliente {
                nombre: f.nombre_cliente,
                telefono: f.telefono,
                direccion: f.direccion,
                notas: f.notas,
            }),
            valores: Some(Valores {
                moneda: f.moneda,
                total: f.total,
                flete: f.flete,
            }),
        })
    }
}

#[derive(sqlx::FromRow)]
struct FilaFicha {
    #[sqlx(flatten)]
    resumen: FilaResumen,
    cliente_id: Option<i64>,
    tienda: Option<String>,
    actualizado_en_origen: Option<jiff_sqlx::Timestamp>,
    sincronizado_en: jiff_sqlx::Timestamp,
    retirado: bool,
}

#[derive(sqlx::FromRow)]
struct FilaLinea {
    nombre: String,
    cantidad: i64,
    producto_id_externo: Option<i64>,
    producto_id: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct FilaCambio {
    estado: String,
    grupo: String,
    grupo_anterior: Option<String>,
    ocurrido_en: jiff_sqlx::Timestamp,
}

impl TryFrom<FilaCambio> for CambioDeGrupo {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaCambio) -> Result<Self, Self::Error> {
        Ok(Self {
            estado: f.estado,
            grupo: grupo(&f.grupo)?,
            grupo_anterior: f.grupo_anterior.as_deref().map(grupo).transpose()?,
            ocurrido_en: f.ocurrido_en.to_jiff(),
        })
    }
}

#[derive(sqlx::FromRow)]
struct FilaEstado {
    id: i64,
    pais: String,
    nombre: String,
    grupo_sugerido: String,
    grupo_asignado: Option<String>,
    pedidos: i64,
    visto_primera_vez_en: jiff_sqlx::Timestamp,
    version: i32,
}

impl TryFrom<FilaEstado> for EstadoExterno {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaEstado) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            pais: f.pais,
            nombre: f.nombre,
            grupo_sugerido: grupo(&f.grupo_sugerido)?,
            grupo_asignado: f.grupo_asignado.as_deref().map(grupo).transpose()?,
            pedidos: conteo(f.pedidos, "pedidos del estado")?,
            visto_primera_vez_en: f.visto_primera_vez_en.to_jiff(),
            version: f.version,
        })
    }
}

/// Estados de la empresa `$1`, con cuántos pedidos sin retirar tiene cada uno.
fn consulta_estados(resto: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!(
        "SELECT e.id, e.pais, e.nombre, e.grupo_sugerido::text AS grupo_sugerido, \
                e.grupo_asignado::text AS grupo_asignado, \
                (SELECT count(*) FROM pedidos.pedido p \
                 WHERE p.empresa_id = e.empresa_id AND p.estado_externo_id = e.id AND p.retirado_en IS NULL) AS pedidos, \
                e.visto_primera_vez_en, e.version \
         FROM pedidos.estado_externo e \
         WHERE e.empresa_id = $1 {resto}"
    ))
}

#[derive(sqlx::FromRow)]
struct FilaSinCatalogo {
    pais: String,
    producto_id_externo: Option<i64>,
    nombre: String,
    pedidos: i64,
    ultimo_pedido_en: jiff_sqlx::Timestamp,
}

/// Los parámetros de una consulta armada por partes: cada valor que se agrega devuelve su marcador (`$3`).
#[derive(Default)]
struct Parametros {
    argumentos: PgArguments,
}

impl Parametros {
    fn agregar<'t, T>(&mut self, valor: T) -> Result<String, ErrorPersistencia>
    where
        T: Encode<'t, Postgres> + Type<Postgres>,
    {
        self.argumentos
            .add(valor)
            .map_err(|e| ErrorPersistencia::Otro(format!("parámetro de la consulta: {e}")))?;
        Ok(format!("${}", self.argumentos.len()))
    }
}

/// PED-10 · Las condiciones de una lista (para `pedidos.pedido p`). Solo se agregan las que hacen falta, para que
/// el planificador use los índices de la empresa y la fecha; los valores van siempre como parámetros.
///
/// El texto coincide como en `pedidos.buscar` (ADR 0010): nombre, productos, ciudad y guía sin tildes ni
/// mayúsculas; el número desde 3 dígitos y el celular desde 4. Aquí no usa los índices de trigramas (con la RLS
/// no se puede): filtra los pedidos de los grupos y los días, después de la empresa.
fn condiciones_de_lista(
    empresa: IdEmpresa,
    filtro: &FiltroDeLista,
    despues_de: Option<Cursor>,
    parametros: &mut Parametros,
) -> Result<String, ErrorPersistencia> {
    let mut sql = format!(
        "p.empresa_id = {} AND p.retirado_en IS NULL",
        parametros.agregar(empresa.valor())?
    );
    if !filtro.grupos.is_empty() {
        let claves: Vec<&str> = filtro.grupos.iter().map(|g| g.clave()).collect();
        let marcador = parametros.agregar(claves)?;
        sql.push_str(&format!(
            " AND p.grupo = ANY({marcador}::text[]::pedidos.grupo_estado[])"
        ));
    }
    if let Some(desde) = filtro.desde {
        let marcador = parametros.agregar(desde.to_sqlx())?;
        sql.push_str(&format!(" AND p.fecha_creacion >= {marcador}"));
    }
    if let Some(hasta) = filtro.hasta {
        let marcador = parametros.agregar(hasta.to_sqlx())?;
        sql.push_str(&format!(" AND p.fecha_creacion <= {marcador}"));
    }
    if let Some(tienda) = filtro.tienda {
        let marcador = parametros.agregar(tienda)?;
        sql.push_str(&format!(" AND p.fuente_id = {marcador}"));
    }
    if let Some(texto) = filtro.texto.as_deref() {
        let marcador = parametros.agregar(texto)?;
        let mut alternativas = vec![format!(
            r"nucleo.normalizar(p.nombre_cliente || ' ' || p.resumen_productos || ' ' || p.ciudad || ' ' || coalesce(p.guia, '')) LIKE '%' || replace(replace(replace(nucleo.normalizar({marcador}::text), '\', '\\'), '%', '\%'), '_', '\_') || '%'"
        )];
        let digitos: String = texto.chars().filter(char::is_ascii_digit).collect();
        if digitos.len() >= 3 {
            let patron = parametros.agregar(format!("%{digitos}%"))?;
            alternativas.push(format!("p.id_externo::text LIKE {patron}"));
            if digitos.len() >= 4 {
                alternativas.push(format!("p.telefono_digitos LIKE {patron}"));
            }
        }
        sql.push_str(&format!(" AND ({})", alternativas.join(" OR ")));
    }
    if let Some(cursor) = despues_de {
        let creado_en = parametros.agregar(cursor.creado_en.to_sqlx())?;
        let id = parametros.agregar(cursor.id)?;
        sql.push_str(&format!(" AND (p.creado_en_origen, p.id) < ({creado_en}, {id})"));
    }
    Ok(sql)
}

#[async_trait]
impl RepositorioPedidos<UnidadDeTrabajo> for PedidosPg {
    async fn buscar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        texto: &str,
        tienda: Option<i64>,
        limite: u32,
    ) -> Result<Vec<PedidoResumen>, ErrorPersistencia> {
        // `pedidos.buscar` usa los índices de trigramas y devuelve los IDs (ADR 0010), ya de la tienda antes del
        // límite; los datos se leen aquí, con la RLS.
        let consulta = sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_RESUMEN} {DESDE_PEDIDO} \
             WHERE p.empresa_id = $1 AND p.id = ANY(ARRAY(SELECT pedidos.buscar($2, $3, $4))) \
             ORDER BY p.creado_en_origen DESC, p.id DESC"
        ));
        let filas: Vec<FilaResumen> = sqlx::query_as(consulta)
            .bind(empresa.valor())
            .bind(texto)
            .bind(i32::try_from(limite).unwrap_or(i32::MAX))
            .bind(tienda)
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        filas.into_iter().map(TryInto::try_into).collect()
    }

    async fn listar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        filtro: &FiltroDeLista,
        despues_de: Option<Cursor>,
        limite: u32,
    ) -> Result<Vec<PedidoResumen>, ErrorPersistencia> {
        let mut parametros = Parametros::default();
        let condiciones = condiciones_de_lista(empresa, filtro, despues_de, &mut parametros)?;
        let limite = parametros.agregar(i64::from(limite))?;
        let consulta = sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_RESUMEN} {DESDE_PEDIDO} WHERE {condiciones} \
             ORDER BY p.creado_en_origen DESC, p.id DESC LIMIT {limite}"
        ));
        let filas: Vec<FilaResumen> = sqlx::query_as_with(consulta, parametros.argumentos)
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        filas.into_iter().map(TryInto::try_into).collect()
    }

    async fn contar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        filtro: &FiltroDeLista,
    ) -> Result<u32, ErrorPersistencia> {
        let mut parametros = Parametros::default();
        let condiciones = condiciones_de_lista(empresa, filtro, None, &mut parametros)?;
        let consulta = sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM pedidos.pedido p WHERE {condiciones}"
        ));
        let pedidos: i64 = sqlx::query_scalar_with(consulta, parametros.argumentos)
            .fetch_one(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        conteo(pedidos, "pedidos de la lista")
    }

    async fn tiendas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Tienda>, ErrorPersistencia> {
        Ok(super::para_gestion::fuentes(c, empresa)
            .await?
            .into_iter()
            .map(|f| Tienda {
                id: f.id,
                nombre: f.nombre,
                pais: f.pais,
            })
            .collect())
    }

    async fn zona(&self, c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia> {
        configuracion::api::zona_horaria(c, empresa).await
    }

    async fn ficha(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<FichaPedido>, ErrorPersistencia> {
        let consulta = sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_RESUMEN}, p.cliente_id, p.tienda, p.actualizado_en_origen, p.sincronizado_en, \
                    p.retirado_en IS NOT NULL AS retirado \
             {DESDE_PEDIDO} WHERE p.empresa_id = $1 AND p.id = $2"
        ));
        let fila: Option<FilaFicha> = sqlx::query_as(consulta)
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        let Some(fila) = fila else {
            return Ok(None);
        };

        let lineas: Vec<FilaLinea> = sqlx::query_as(
            "SELECT l.nombre_producto AS nombre, l.cantidad::bigint AS cantidad, l.producto_id_externo, l.producto_id \
             FROM pedidos.linea l WHERE l.empresa_id = $1 AND l.pedido_id = $2 ORDER BY l.posicion",
        )
        .bind(empresa.valor())
        .bind(id)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let catalogados: Vec<i64> = lineas.iter().filter_map(|l| l.producto_id).collect();
        let nombres = productos::api::nombres(c, empresa, &catalogados).await?;
        let lineas = lineas
            .into_iter()
            .map(|l| {
                Ok(LineaDelPedido {
                    nombre: l.nombre,
                    cantidad: conteo(l.cantidad, "cantidad")?,
                    producto_id_externo: l.producto_id_externo,
                    producto: l
                        .producto_id
                        .and_then(|p| nombres.get(&p).map(|nombre| (p, nombre.clone()))),
                })
            })
            .collect::<Result<_, ErrorPersistencia>>()?;

        let historial: Vec<FilaCambio> = sqlx::query_as(
            "SELECT e.nombre AS estado, h.grupo::text AS grupo, h.grupo_anterior::text AS grupo_anterior, \
                    h.ocurrido_en \
             FROM pedidos.historial_estado h \
             JOIN pedidos.estado_externo e ON e.empresa_id = h.empresa_id AND e.id = h.estado_externo_id \
             WHERE h.empresa_id = $1 AND h.pedido_id = $2 ORDER BY h.ocurrido_en, h.id",
        )
        .bind(empresa.valor())
        .bind(id)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;

        Ok(Some(FichaPedido {
            pedido: fila.resumen.try_into()?,
            cliente_id: fila.cliente_id,
            tienda: fila.tienda,
            actualizado_en_origen: fila.actualizado_en_origen.map(|t| t.to_jiff()),
            sincronizado_en: fila.sincronizado_en.to_jiff(),
            retirado: fila.retirado,
            lineas,
            historial: historial
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            historial_del_cliente: None,
        }))
    }

    async fn historial_del_cliente(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cliente: i64,
        excepto: i64,
        limite: u32,
    ) -> Result<HistorialDelCliente, ErrorPersistencia> {
        let conteos: Vec<(String, i64)> = sqlx::query_as(
            "SELECT grupo::text, count(*) FROM pedidos.pedido \
             WHERE empresa_id = $1 AND cliente_id = $2 AND retirado_en IS NULL GROUP BY grupo",
        )
        .bind(empresa.valor())
        .bind(cliente)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let mut por_grupo = conteos
            .into_iter()
            .map(|(g, n)| Ok((grupo(&g)?, conteo(n, "pedidos del cliente")?)))
            .collect::<Result<Vec<_>, ErrorPersistencia>>()?;
        por_grupo.sort_by_key(|(g, _)| *g);
        let consulta = sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_RESUMEN} {DESDE_PEDIDO} \
             WHERE p.empresa_id = $1 AND p.cliente_id = $2 AND p.id <> $3 AND p.retirado_en IS NULL \
             ORDER BY p.creado_en_origen DESC, p.id DESC LIMIT $4"
        ));
        let otros: Vec<FilaResumen> = sqlx::query_as(consulta)
            .bind(empresa.valor())
            .bind(cliente)
            .bind(excepto)
            .bind(i64::from(limite))
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(HistorialDelCliente {
            pedidos: por_grupo.iter().map(|(_, n)| n).sum(),
            por_grupo,
            otros: otros
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }

    async fn estados(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<EstadoExterno>, ErrorPersistencia> {
        let filas: Vec<FilaEstado> =
            sqlx::query_as(consulta_estados("ORDER BY e.pais, nucleo.normalizar(e.nombre)"))
                .bind(empresa.valor())
                .fetch_all(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        filas.into_iter().map(TryInto::try_into).collect()
    }

    async fn estado(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<EstadoExterno>, ErrorPersistencia> {
        let fila: Option<FilaEstado> = sqlx::query_as(consulta_estados("AND e.id = $2"))
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        fila.map(TryInto::try_into).transpose()
    }

    async fn asignar_grupo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        grupo: Option<Grupo>,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE pedidos.estado_externo \
             SET grupo_asignado = $4::text::pedidos.grupo_estado, actualizado_por = $5, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $3",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(version)
        .bind(grupo.map(Grupo::clave))
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }

    async fn productos_sin_catalogo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        tienda: Option<i64>,
    ) -> Result<Vec<ProductoSinCatalogo>, ErrorPersistencia> {
        // Un producto de Dropi puede llegar con nombres distintos: se agrupa por país y por su ID y, sin él,
        // por el nombre (el mismo ID puede ser otro producto en otro país). Se muestra el nombre del pedido más
        // reciente.
        let filas: Vec<FilaSinCatalogo> = sqlx::query_as(
            "SELECT f.pais, max(l.producto_id_externo) AS producto_id_externo, \
                    (array_agg(l.nombre_producto ORDER BY p.creado_en_origen DESC))[1] AS nombre, \
                    count(DISTINCT l.pedido_id) AS pedidos, max(p.creado_en_origen) AS ultimo_pedido_en \
             FROM pedidos.linea l \
             JOIN pedidos.pedido p ON p.empresa_id = l.empresa_id AND p.id = l.pedido_id \
             JOIN pedidos.fuente f ON f.empresa_id = p.empresa_id AND f.id = p.fuente_id \
             WHERE l.empresa_id = $1 AND l.producto_id IS NULL AND p.retirado_en IS NULL \
               AND ($3::bigint IS NULL OR p.fuente_id = $3) \
             GROUP BY f.pais, coalesce('id:' || l.producto_id_externo, 'nombre:' || nucleo.normalizar(l.nombre_producto)) \
             ORDER BY pedidos DESC, ultimo_pedido_en DESC LIMIT $2",
        )
        .bind(empresa.valor())
        .bind(LIMITE_SIN_CATALOGO)
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(ProductoSinCatalogo {
                    pais: f.pais,
                    producto_id_externo: f.producto_id_externo,
                    nombre: f.nombre,
                    pedidos: conteo(f.pedidos, "pedidos sin catálogo")?,
                    ultimo_pedido_en: f.ultimo_pedido_en.to_jiff(),
                })
            })
            .collect()
    }
}
