//! Transportadoras, recomendaciones y oficinas de cada empresa con PostgreSQL. La RLS limita cada consulta a la empresa
//! del alcance; además, toda consulta filtra por empresa (defensa en profundidad). Los productos que van con otra
//! transportadora en una ciudad se nombran con la fachada de `productos`.

use std::collections::HashMap;

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use super::corrupto;
use crate::api::{
    LugarDelPedido, OficinaDeLaCiudad, ProductosConOtraTransportadora, RecomendacionParaElPedido,
    TransportadoraConNombre,
};
use crate::aplicacion::puertos::{
    CatalogoDeProductos, EnviosDeEmpresa, Guardado, MunicipioResumen, Oficina, ProductoResumen,
    PropuestaDeOficina, Recomendacion, RecomendacionDeProductos, TransportadoraDeEmpresa,
    TransportadoraResumen, UsosDeOficinas,
};
use crate::dominio::{
    DatosOficina, DatosRecomendacion, DatosTransportadorasDeEmpresa, DeProductos, IdTransportadora,
    OficinaParaContar, PropuestaContada,
};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct EnviosPg;

/// El municipio reconocido (o no) de una recomendación u oficina: `m` y `d` en la consulta.
#[derive(sqlx::FromRow)]
struct ColumnasMunicipio {
    municipio_id: Option<i32>,
    municipio_codigo: Option<String>,
    municipio_nombre: Option<String>,
    municipio_departamento: Option<String>,
}

impl ColumnasMunicipio {
    fn resumen(self) -> Option<MunicipioResumen> {
        Some(MunicipioResumen {
            id: self.municipio_id?,
            codigo: self.municipio_codigo?,
            nombre: self.municipio_nombre?,
            departamento: self.municipio_departamento?,
        })
    }
}

const COLUMNAS_MUNICIPIO: &str = "m.id AS municipio_id, m.codigo AS municipio_codigo, \
                                  m.nombre AS municipio_nombre, d.nombre AS municipio_departamento";

/// Si la transportadora de la columna `{columna}` (de la tabla `{tabla}`, con `empresa_id`) está en la
/// lista de la empresa.
fn en_la_lista(tabla: &str, columna: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM envios.transportadora_de_empresa te \
                 WHERE te.empresa_id = {tabla}.empresa_id AND te.transportadora_id = {tabla}.{columna})"
    )
}

#[derive(sqlx::FromRow)]
struct FilaTransportadoraDeEmpresa {
    id: i16,
    pais: String,
    nombre: String,
    activa: bool,
    nota: Option<String>,
}

/// La transportadora y la alterna de una recomendación: `t` y `a` en la consulta. La de una ciudad puede faltar
/// (solo tiene la de algunos productos); la de unos productos, no.
#[derive(sqlx::FromRow)]
struct ColumnasTransportadoras {
    transportadora_id: Option<i16>,
    transportadora_nombre: Option<String>,
    transportadora_de_la_empresa: bool,
    alterna_id: Option<i16>,
    alterna_nombre: Option<String>,
    alterna_de_la_empresa: bool,
}

impl ColumnasTransportadoras {
    fn resumenes(self) -> (Option<TransportadoraResumen>, Option<TransportadoraResumen>) {
        let alterna = self
            .alterna_id
            .zip(self.alterna_nombre)
            .map(|(id, nombre)| TransportadoraResumen {
                id,
                nombre,
                de_la_empresa: self.alterna_de_la_empresa,
            });
        let transportadora = self
            .transportadora_id
            .zip(self.transportadora_nombre)
            .map(|(id, nombre)| TransportadoraResumen {
                id,
                nombre,
                de_la_empresa: self.transportadora_de_la_empresa,
            });
        (transportadora, alterna)
    }
}

/// Las columnas de [`ColumnasTransportadoras`] para una tabla con `transportadora_id`, `alterna_id` y `empresa_id`.
fn columnas_transportadoras(tabla: &str) -> String {
    let transportadora_en_la_lista = en_la_lista(tabla, "transportadora_id");
    let alterna_en_la_lista = en_la_lista(tabla, "alterna_id");
    format!(
        "t.id AS transportadora_id, t.nombre AS transportadora_nombre, \
         {transportadora_en_la_lista} AS transportadora_de_la_empresa, \
         a.id AS alterna_id, a.nombre AS alterna_nombre, \
         {alterna_en_la_lista} AS alterna_de_la_empresa"
    )
}

#[derive(sqlx::FromRow)]
struct FilaRecomendacion {
    id: i64,
    ciudad: String,
    nota: Option<String>,
    version: i32,
    #[sqlx(flatten)]
    municipio: ColumnasMunicipio,
    #[sqlx(flatten)]
    transportadoras: ColumnasTransportadoras,
}

impl FilaRecomendacion {
    fn con_productos(self, por_producto: Vec<RecomendacionDeProductos>) -> Recomendacion {
        let (transportadora, alterna) = self.transportadoras.resumenes();
        Recomendacion {
            id: self.id,
            ciudad: self.ciudad,
            municipio: self.municipio.resumen(),
            transportadora,
            alterna,
            nota: self.nota,
            por_producto,
            version: self.version,
        }
    }
}

/// Recomendaciones de la empresa `$1`.
fn consulta_recomendaciones(resto: &str) -> sqlx::AssertSqlSafe<String> {
    let transportadoras = columnas_transportadoras("r");
    sqlx::AssertSqlSafe(format!(
        "SELECT r.id, r.ciudad, r.nota, r.version, {COLUMNAS_MUNICIPIO}, {transportadoras} \
         FROM envios.recomendacion r \
         LEFT JOIN envios.transportadora t ON t.id = r.transportadora_id \
         LEFT JOIN envios.transportadora a ON a.id = r.alterna_id \
         LEFT JOIN envios.municipio m ON m.id = r.municipio_id \
         LEFT JOIN envios.departamento d ON d.id = m.departamento_id \
         WHERE r.empresa_id = $1 {resto}"
    ))
}

#[derive(sqlx::FromRow)]
struct FilaDeProducto {
    recomendacion_id: i64,
    producto_id: i64,
    nota: Option<String>,
    #[sqlx(flatten)]
    transportadoras: ColumnasTransportadoras,
}

/// Los productos que van con otra transportadora en cada ciudad de la empresa (o solo en la de una recomendación),
/// por recomendación.
async fn por_producto(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    recomendacion: Option<i64>,
) -> Result<HashMap<i64, Vec<RecomendacionDeProductos>>, ErrorPersistencia> {
    let transportadoras = columnas_transportadoras("p");
    let mut filas: Vec<FilaDeProducto> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.recomendacion_id, p.producto_id, p.nota, {transportadoras} \
         FROM envios.recomendacion_producto p \
         JOIN envios.transportadora t ON t.id = p.transportadora_id \
         LEFT JOIN envios.transportadora a ON a.id = p.alterna_id \
         WHERE p.empresa_id = $1 AND ($2::bigint IS NULL OR p.recomendacion_id = $2)"
    )))
    .bind(empresa.valor())
    .bind(recomendacion)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    if filas.is_empty() {
        return Ok(HashMap::new());
    }
    // El catálogo viene por nombre: ese es el orden de los productos en cada ciudad.
    let catalogo: HashMap<i64, (usize, ProductoResumen)> = EnviosPg
        .productos(c, empresa)
        .await?
        .into_iter()
        .enumerate()
        .map(|(orden, p)| (p.id, (orden, p)))
        .collect();
    filas.sort_by_key(|f| catalogo.get(&f.producto_id).map(|(orden, _)| *orden));
    let mut listas: HashMap<i64, Vec<RecomendacionDeProductos>> = HashMap::new();
    for f in filas {
        let (_, producto) = catalogo
            .get(&f.producto_id)
            .ok_or_else(|| corrupto("producto de una recomendación"))?;
        let (Some(transportadora), alterna) = f.transportadoras.resumenes() else {
            return Err(corrupto("transportadora de unos productos en una ciudad"));
        };
        RecomendacionDeProductos::juntar(
            listas.entry(f.recomendacion_id).or_default(),
            producto.clone(),
            transportadora,
            alterna,
            f.nota,
        );
    }
    Ok(listas)
}

/// Deja la ciudad de una recomendación con esas transportadoras por producto: quita las que no vienen.
async fn guardar_por_producto(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    recomendacion: i64,
    lista: &[DeProductos],
) -> Result<(), ErrorPersistencia> {
    let una_por_producto: Vec<(i64, &DeProductos)> = lista
        .iter()
        .flat_map(|d| d.productos.iter().map(move |producto| (*producto, d)))
        .collect();
    sqlx::query(
        "WITH quitados AS ( \
           DELETE FROM envios.recomendacion_producto \
           WHERE empresa_id = $1 AND recomendacion_id = $2 AND NOT (producto_id = ANY($3))) \
         INSERT INTO envios.recomendacion_producto \
           (empresa_id, recomendacion_id, producto_id, transportadora_id, alterna_id, nota) \
         SELECT $1, $2, n.producto_id, n.transportadora_id, n.alterna_id, n.nota \
         FROM unnest($3::bigint[], $4::smallint[], $5::smallint[], $6::text[]) \
              AS n(producto_id, transportadora_id, alterna_id, nota) \
         ON CONFLICT (empresa_id, recomendacion_id, producto_id) DO UPDATE \
         SET transportadora_id = EXCLUDED.transportadora_id, alterna_id = EXCLUDED.alterna_id, \
             nota = EXCLUDED.nota",
    )
    .bind(empresa.valor())
    .bind(recomendacion)
    .bind(una_por_producto.iter().map(|(p, _)| *p).collect::<Vec<i64>>())
    .bind(
        una_por_producto
            .iter()
            .map(|(_, d)| d.transportadora.valor())
            .collect::<Vec<i16>>(),
    )
    .bind(
        una_por_producto
            .iter()
            .map(|(_, d)| d.alterna.map(IdTransportadora::valor))
            .collect::<Vec<Option<i16>>>(),
    )
    .bind(
        una_por_producto
            .iter()
            .map(|(_, d)| d.nota.as_deref())
            .collect::<Vec<Option<&str>>>(),
    )
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct FilaOficina {
    id: i64,
    departamento: String,
    ciudad: String,
    direccion: String,
    nota: Option<String>,
    usos: i32,
    activa: bool,
    version: i32,
    #[sqlx(flatten)]
    municipio: ColumnasMunicipio,
    transportadora_id: Option<i16>,
    transportadora_nombre: Option<String>,
    transportadora_de_la_empresa: bool,
}

/// Un `nucleo.conteo` (nunca negativo).
fn conteo(valor: i32) -> u32 {
    u32::try_from(valor).unwrap_or(0)
}

/// Un conteo para guardarlo (`nucleo.conteo` es un `integer`).
fn a_conteo(valor: u32) -> i32 {
    i32::try_from(valor).unwrap_or(i32::MAX)
}

impl From<FilaOficina> for Oficina {
    fn from(f: FilaOficina) -> Self {
        Self {
            id: f.id,
            departamento: f.departamento,
            ciudad: f.ciudad,
            municipio: f.municipio.resumen(),
            direccion: f.direccion,
            transportadora: f
                .transportadora_id
                .zip(f.transportadora_nombre)
                .map(|(id, nombre)| TransportadoraResumen {
                    id,
                    nombre,
                    de_la_empresa: f.transportadora_de_la_empresa,
                }),
            nota: f.nota,
            usos: conteo(f.usos),
            activa: f.activa,
            version: f.version,
        }
    }
}

/// Oficinas de la empresa `$1`.
fn consulta_oficinas(resto: &str) -> sqlx::AssertSqlSafe<String> {
    let en_la_lista = en_la_lista("o", "transportadora_id");
    sqlx::AssertSqlSafe(format!(
        "SELECT o.id, o.departamento, o.ciudad, o.direccion, o.nota, o.usos::integer AS usos, o.activa, o.version, {COLUMNAS_MUNICIPIO}, \
                t.id AS transportadora_id, t.nombre AS transportadora_nombre, \
                {en_la_lista} AS transportadora_de_la_empresa \
         FROM envios.oficina o \
         LEFT JOIN envios.transportadora t ON t.id = o.transportadora_id \
         LEFT JOIN envios.municipio m ON m.id = o.municipio_id \
         LEFT JOIN envios.departamento d ON d.id = m.departamento_id \
         WHERE o.empresa_id = $1 {resto}"
    ))
}

#[derive(sqlx::FromRow)]
struct FilaOficinaDeLaCiudad {
    id: i64,
    direccion: String,
    ciudad: String,
    departamento: String,
    transportadora_id: Option<i16>,
    transportadora: Option<String>,
    nota: Option<String>,
}

/// ENV-08 · Ver [`crate::api::oficinas_de_la_ciudad`]. Usa `oficina_municipio_idx` o recorre las activas de la
/// empresa (unas cientos).
pub(crate) async fn oficinas_de_la_ciudad(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    lugar: LugarDelPedido<'_>,
) -> Result<Vec<OficinaDeLaCiudad>, ErrorPersistencia> {
    if lugar.municipio.is_none() && lugar.ciudad.trim().is_empty() {
        return Ok(Vec::new());
    }
    let filas: Vec<FilaOficinaDeLaCiudad> = sqlx::query_as(
        "SELECT o.id, o.direccion, o.ciudad, o.departamento, o.transportadora_id, t.nombre AS transportadora, o.nota \
         FROM envios.oficina o \
         LEFT JOIN envios.transportadora t ON t.id = o.transportadora_id \
         WHERE o.empresa_id = $1 AND o.activa \
           AND (($2::integer IS NOT NULL AND o.municipio_id = $2) \
                OR (nucleo.normalizar(o.ciudad) = nucleo.normalizar($4) \
                    AND (btrim($3) = '' OR o.departamento = '' \
                         OR nucleo.normalizar(o.departamento) = nucleo.normalizar($3)))) \
         ORDER BY ($5::smallint IS NOT NULL AND o.transportadora_id = $5) DESC, o.usos DESC, \
                  nucleo.normalizar(o.direccion), o.id \
         LIMIT 20",
    )
    .bind(empresa.valor())
    .bind(lugar.municipio)
    .bind(lugar.departamento)
    .bind(lugar.ciudad)
    .bind(lugar.transportadora)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|f| OficinaDeLaCiudad {
            id: f.id,
            direccion: f.direccion,
            ciudad: f.ciudad,
            departamento: f.departamento,
            transportadora_id: f.transportadora_id,
            transportadora: f.transportadora,
            nota: f.nota,
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct FilaParaElPedido {
    /// La del producto, o `None` para la de la ciudad.
    producto_id: Option<i64>,
    ciudad: String,
    nota: Option<String>,
    /// La de la ciudad puede faltar (solo tiene la de algunos productos).
    transportadora_id: Option<i16>,
    transportadora_nombre: Option<String>,
    alterna_id: Option<i16>,
    alterna_nombre: Option<String>,
}

impl FilaParaElPedido {
    fn transportadoras(&self) -> (Option<TransportadoraConNombre>, Option<TransportadoraConNombre>) {
        let con_nombre = |id: Option<i16>, nombre: &Option<String>| {
            id.zip(nombre.clone())
                .map(|(id, nombre)| TransportadoraConNombre { id, nombre })
        };
        (
            con_nombre(self.transportadora_id, &self.transportadora_nombre),
            con_nombre(self.alterna_id, &self.alterna_nombre),
        )
    }
}

/// ENV-12 · Ver [`crate::api::recomendacion_del_pedido`]. Una ciudad tiene a lo sumo una recomendación por
/// municipio y una por nombre (`recomendacion_municipio_uk`, `recomendacion_ciudad_uk`): gana la del municipio. Una
/// recomendación de otro municipio con el mismo nombre (o de otro departamento, si el pedido no tiene municipio) no
/// cuenta.
pub(crate) async fn recomendacion_del_pedido(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    lugar: LugarDelPedido<'_>,
    productos: &[i64],
) -> Result<Option<RecomendacionParaElPedido>, ErrorPersistencia> {
    if lugar.municipio.is_none() && lugar.ciudad.trim().is_empty() {
        return Ok(None);
    }
    let filas: Vec<FilaParaElPedido> = sqlx::query_as(
        "WITH r AS ( \
           SELECT r.id, r.ciudad, r.nota, r.transportadora_id, r.alterna_id \
           FROM envios.recomendacion r \
           LEFT JOIN envios.municipio m ON m.id = r.municipio_id \
           LEFT JOIN envios.departamento d ON d.id = m.departamento_id \
           WHERE r.empresa_id = $1 \
             AND (($2::integer IS NOT NULL AND r.municipio_id = $2) \
                  OR (nucleo.normalizar(r.ciudad) = nucleo.normalizar($4) \
                      AND (r.municipio_id IS NULL \
                           OR ($2::integer IS NULL \
                               AND (btrim($3) = '' OR nucleo.normalizar(d.nombre) = nucleo.normalizar($3)))))) \
           ORDER BY ($2::integer IS NOT NULL AND r.municipio_id = $2) DESC \
           LIMIT 1) \
         SELECT NULL::bigint AS producto_id, r.ciudad, r.nota, \
                t.id AS transportadora_id, t.nombre AS transportadora_nombre, \
                a.id AS alterna_id, a.nombre AS alterna_nombre \
         FROM r \
         LEFT JOIN envios.transportadora t ON t.id = r.transportadora_id \
         LEFT JOIN envios.transportadora a ON a.id = r.alterna_id \
         UNION ALL \
         SELECT p.producto_id, r.ciudad, p.nota, \
                t.id, t.nombre, a.id, a.nombre \
         FROM r \
         JOIN envios.recomendacion_producto p \
           ON p.empresa_id = $1 AND p.recomendacion_id = r.id AND p.producto_id = ANY($5) \
         JOIN envios.transportadora t ON t.id = p.transportadora_id \
         LEFT JOIN envios.transportadora a ON a.id = p.alterna_id",
    )
    .bind(empresa.valor())
    .bind(lugar.municipio)
    .bind(lugar.departamento)
    .bind(lugar.ciudad)
    .bind(productos)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let Some(de_la_ciudad) = filas.iter().find(|f| f.producto_id.is_none()) else {
        return Ok(None);
    };
    let (transportadora, alterna) = de_la_ciudad.transportadoras();
    let mut recomendacion = RecomendacionParaElPedido {
        ciudad: de_la_ciudad.ciudad.clone(),
        transportadora,
        alterna,
        nota: de_la_ciudad.nota.clone(),
        por_producto: Vec::new(),
    };
    let por_id: HashMap<i64, &FilaParaElPedido> = filas
        .iter()
        .filter_map(|f| f.producto_id.map(|id| (id, f)))
        .collect();
    // En el orden de los productos del pedido, juntos los que van igual.
    for producto in productos {
        let Some(f) = por_id.get(producto) else {
            continue;
        };
        let (Some(transportadora), alterna) = f.transportadoras() else {
            return Err(corrupto("transportadora de un producto en una ciudad"));
        };
        let igual = recomendacion
            .por_producto
            .iter_mut()
            .find(|g| g.transportadora == transportadora && g.alterna == alterna && g.nota == f.nota);
        match igual {
            Some(g) if !g.productos.contains(producto) => g.productos.push(*producto),
            Some(_) => {}
            None => recomendacion.por_producto.push(ProductosConOtraTransportadora {
                productos: vec![*producto],
                transportadora,
                alterna,
                nota: f.nota.clone(),
            }),
        }
    }
    // Sin la de la ciudad ni la de ningún producto del pedido, no se recomienda nada.
    if recomendacion.transportadora.is_none() && recomendacion.por_producto.is_empty() {
        return Ok(None);
    }
    Ok(Some(recomendacion))
}

#[async_trait]
impl CatalogoDeProductos<UnidadDeTrabajo> for EnviosPg {
    async fn productos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<ProductoResumen>, ErrorPersistencia> {
        Ok(productos::api::catalogo(c, empresa)
            .await?
            .into_iter()
            .map(|p| ProductoResumen {
                id: p.id,
                pais: p.pais,
                nombre: p.nombre,
                activo: p.activo,
            })
            .collect())
    }
}

#[async_trait]
impl EnviosDeEmpresa<UnidadDeTrabajo> for EnviosPg {
    async fn transportadoras_de_la_empresa(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<TransportadoraDeEmpresa>, ErrorPersistencia> {
        let filas: Vec<FilaTransportadoraDeEmpresa> = sqlx::query_as(
            "SELECT t.id, t.pais, t.nombre, t.activa, te.nota \
             FROM envios.transportadora_de_empresa te \
             JOIN envios.transportadora t ON t.id = te.transportadora_id \
             WHERE te.empresa_id = $1 \
             ORDER BY t.pais, nucleo.normalizar(t.nombre)",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| TransportadoraDeEmpresa {
                id: f.id,
                pais: f.pais,
                nombre: f.nombre,
                activa: f.activa,
                nota: f.nota,
            })
            .collect())
    }

    async fn guardar_transportadoras(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        datos: &DatosTransportadorasDeEmpresa,
    ) -> Result<(), ErrorPersistencia> {
        let ids: Vec<i16> = datos.ids().map(IdTransportadora::valor).collect();
        let notas: Vec<Option<&str>> = datos.elegidas.iter().map(|(_, nota)| nota.as_deref()).collect();
        sqlx::query(
            "DELETE FROM envios.transportadora_de_empresa \
             WHERE empresa_id = $1 AND NOT (transportadora_id = ANY ($2::smallint[]))",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        sqlx::query(
            "INSERT INTO envios.transportadora_de_empresa (empresa_id, transportadora_id, nota) \
             SELECT $1, s.id, s.nota FROM unnest($2::smallint[], $3::text[]) AS s(id, nota) \
             ON CONFLICT (empresa_id, transportadora_id) DO UPDATE SET nota = EXCLUDED.nota",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .bind(&notas)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn recomendaciones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Recomendacion>, ErrorPersistencia> {
        let filas: Vec<FilaRecomendacion> =
            sqlx::query_as(consulta_recomendaciones("ORDER BY nucleo.normalizar(r.ciudad)"))
                .bind(empresa.valor())
                .fetch_all(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        let mut de_sus_productos = por_producto(c, empresa, None).await?;
        Ok(filas
            .into_iter()
            .map(|f| {
                let suyas = de_sus_productos.remove(&f.id).unwrap_or_default();
                f.con_productos(suyas)
            })
            .collect())
    }

    async fn recomendacion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Recomendacion>, ErrorPersistencia> {
        let fila: Option<FilaRecomendacion> = sqlx::query_as(consulta_recomendaciones("AND r.id = $2"))
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        let Some(fila) = fila else {
            return Ok(None);
        };
        let suyas = por_producto(c, empresa, Some(id))
            .await?
            .remove(&id)
            .unwrap_or_default();
        Ok(Some(fila.con_productos(suyas)))
    }

    async fn crear_recomendacion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        g: Guardado<'_, DatosRecomendacion>,
    ) -> Result<i64, ErrorPersistencia> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO envios.recomendacion \
               (empresa_id, ciudad, municipio_id, transportadora_id, alterna_id, nota, actualizado_por) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&g.datos.ciudad)
        .bind(g.municipio)
        .bind(g.datos.transportadora.map(IdTransportadora::valor))
        .bind(g.datos.alterna.map(IdTransportadora::valor))
        .bind(g.datos.nota.as_deref())
        .bind(g.por.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        guardar_por_producto(c, empresa, id, &g.datos.por_producto).await?;
        Ok(id)
    }

    async fn editar_recomendacion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        g: Guardado<'_, DatosRecomendacion>,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE envios.recomendacion \
             SET ciudad = $3, municipio_id = $4, transportadora_id = $5, alterna_id = $6, nota = $7, \
                 actualizado_por = $8, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $9",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(&g.datos.ciudad)
        .bind(g.municipio)
        .bind(g.datos.transportadora.map(IdTransportadora::valor))
        .bind(g.datos.alterna.map(IdTransportadora::valor))
        .bind(g.datos.nota.as_deref())
        .bind(g.por.valor())
        .bind(version)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        if hecho.rows_affected() != 1 {
            return Ok(false);
        }
        guardar_por_producto(c, empresa, id, &g.datos.por_producto).await?;
        Ok(true)
    }

    async fn borrar_recomendacion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query("DELETE FROM envios.recomendacion WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(id)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }

    async fn oficinas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        incluir_inactivas: bool,
    ) -> Result<Vec<Oficina>, ErrorPersistencia> {
        let filas: Vec<FilaOficina> = sqlx::query_as(consulta_oficinas(
            "AND (o.activa OR $2) \
             ORDER BY nucleo.normalizar(o.departamento), nucleo.normalizar(o.ciudad), o.usos DESC, \
                      nucleo.normalizar(o.direccion)",
        ))
        .bind(empresa.valor())
        .bind(incluir_inactivas)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn oficina(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Oficina>, ErrorPersistencia> {
        let fila: Option<FilaOficina> = sqlx::query_as(consulta_oficinas("AND o.id = $2"))
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn crear_oficina(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        g: Guardado<'_, DatosOficina>,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO envios.oficina \
               (empresa_id, departamento, ciudad, municipio_id, direccion, transportadora_id, nota, activa, \
                actualizado_por) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&g.datos.departamento)
        .bind(&g.datos.ciudad)
        .bind(g.municipio)
        .bind(&g.datos.direccion)
        .bind(g.datos.transportadora.map(IdTransportadora::valor))
        .bind(g.datos.nota.as_deref())
        .bind(g.datos.activa)
        .bind(g.por.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn editar_oficina(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        g: Guardado<'_, DatosOficina>,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE envios.oficina \
             SET departamento = $3, ciudad = $4, municipio_id = $5, direccion = $6, transportadora_id = $7, \
                 nota = $8, activa = $9, actualizado_por = $10, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $11",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(&g.datos.departamento)
        .bind(&g.datos.ciudad)
        .bind(g.municipio)
        .bind(&g.datos.direccion)
        .bind(g.datos.transportadora.map(IdTransportadora::valor))
        .bind(g.datos.nota.as_deref())
        .bind(g.datos.activa)
        .bind(g.por.valor())
        .bind(version)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }
}

#[derive(sqlx::FromRow)]
struct FilaOficinaParaContar {
    id: i64,
    municipio_id: Option<i32>,
    departamento: String,
    ciudad: String,
    direccion: String,
}

#[derive(sqlx::FromRow)]
struct FilaPropuesta {
    id: i64,
    clave: String,
    departamento: String,
    ciudad: String,
    direccion: String,
    pedidos: i32,
    ultimo_pedido_en: jiff_sqlx::Timestamp,
    descartada: bool,
    #[sqlx(flatten)]
    municipio: ColumnasMunicipio,
    transportadora_id: Option<i16>,
    transportadora_nombre: Option<String>,
    transportadora_de_la_empresa: bool,
}

impl From<FilaPropuesta> for PropuestaDeOficina {
    fn from(f: FilaPropuesta) -> Self {
        Self {
            id: f.id,
            clave: f.clave,
            departamento: f.departamento,
            ciudad: f.ciudad,
            municipio: f.municipio.resumen(),
            direccion: f.direccion,
            transportadora: f
                .transportadora_id
                .zip(f.transportadora_nombre)
                .map(|(id, nombre)| TransportadoraResumen {
                    id,
                    nombre,
                    de_la_empresa: f.transportadora_de_la_empresa,
                }),
            pedidos: conteo(f.pedidos),
            ultimo_pedido_en: f.ultimo_pedido_en.to_jiff(),
            descartada: f.descartada,
        }
    }
}

/// Propuestas de la empresa `$1`, de la de más pedidos a la de menos.
fn consulta_propuestas(resto: &str) -> sqlx::AssertSqlSafe<String> {
    let en_la_lista = en_la_lista("p", "transportadora_id");
    sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.clave, p.departamento, p.ciudad, p.direccion, p.pedidos::integer AS pedidos, p.ultimo_pedido_en, \
                p.descartada_en IS NOT NULL AS descartada, {COLUMNAS_MUNICIPIO}, \
                t.id AS transportadora_id, t.nombre AS transportadora_nombre, \
                {en_la_lista} AS transportadora_de_la_empresa \
         FROM envios.oficina_propuesta p \
         LEFT JOIN envios.transportadora t ON t.id = p.transportadora_id \
         LEFT JOIN envios.municipio m ON m.id = p.municipio_id \
         LEFT JOIN envios.departamento d ON d.id = m.departamento_id \
         WHERE p.empresa_id = $1 {resto} \
         ORDER BY p.pedidos DESC, p.ultimo_pedido_en DESC, p.id"
    ))
}

#[async_trait]
impl UsosDeOficinas<UnidadDeTrabajo> for EnviosPg {
    async fn oficinas_para_contar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<OficinaParaContar>, ErrorPersistencia> {
        let filas: Vec<FilaOficinaParaContar> = sqlx::query_as(
            "SELECT id, municipio_id, departamento, ciudad, direccion FROM envios.oficina \
             WHERE empresa_id = $1 ORDER BY id",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| OficinaParaContar {
                id: f.id,
                municipio: f.municipio_id,
                departamento: f.departamento,
                ciudad: f.ciudad,
                direccion: f.direccion,
            })
            .collect())
    }

    async fn guardar_usos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usos: &[(i64, u32)],
    ) -> Result<u64, ErrorPersistencia> {
        let (ids, cuantos): (Vec<i64>, Vec<i32>) = usos.iter().map(|(id, n)| (*id, a_conteo(*n))).unzip();
        let hecho = sqlx::query(
            "UPDATE envios.oficina o SET usos = n.usos \
             FROM unnest($2::bigint[], $3::integer[]) AS n(id, usos) \
             WHERE o.empresa_id = $1 AND o.id = n.id AND o.usos IS DISTINCT FROM n.usos",
        )
        .bind(empresa.valor())
        .bind(ids)
        .bind(cuantos)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected())
    }

    async fn sumar_usos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        oficina: i64,
        pedidos: u32,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("UPDATE envios.oficina SET usos = usos + $3 WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(oficina)
            .bind(a_conteo(pedidos))
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn propuestas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<PropuestaDeOficina>, ErrorPersistencia> {
        let filas: Vec<FilaPropuesta> = sqlx::query_as(consulta_propuestas(""))
            .bind(empresa.valor())
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn propuesta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<PropuestaDeOficina>, ErrorPersistencia> {
        let fila: Option<FilaPropuesta> = sqlx::query_as(consulta_propuestas("AND p.id = $2"))
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn guardar_propuestas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        propuestas: &[PropuestaContada],
    ) -> Result<u64, ErrorPersistencia> {
        let columna = |f: fn(&PropuestaContada) -> String| propuestas.iter().map(f).collect::<Vec<String>>();
        let hecho = sqlx::query(
            "INSERT INTO envios.oficina_propuesta AS p \
               (empresa_id, clave, departamento, ciudad, municipio_id, direccion, transportadora_id, pedidos, \
                ultimo_pedido_en) \
             SELECT $1, n.clave, n.departamento, n.ciudad, n.municipio_id, n.direccion, n.transportadora_id, \
                    n.pedidos, n.ultimo::timestamptz \
             FROM unnest($2::text[], $3::text[], $4::text[], $5::integer[], $6::text[], $7::smallint[], \
                         $8::integer[], $9::text[]) \
                  AS n(clave, departamento, ciudad, municipio_id, direccion, transportadora_id, pedidos, ultimo) \
             ON CONFLICT (empresa_id, clave) DO UPDATE \
             SET departamento = EXCLUDED.departamento, ciudad = EXCLUDED.ciudad, \
                 municipio_id = EXCLUDED.municipio_id, direccion = EXCLUDED.direccion, \
                 transportadora_id = EXCLUDED.transportadora_id, pedidos = EXCLUDED.pedidos, \
                 ultimo_pedido_en = EXCLUDED.ultimo_pedido_en \
             WHERE (p.departamento, p.ciudad, p.municipio_id, p.direccion, p.transportadora_id, p.pedidos, \
                    p.ultimo_pedido_en) \
                   IS DISTINCT FROM (EXCLUDED.departamento, EXCLUDED.ciudad, EXCLUDED.municipio_id, \
                    EXCLUDED.direccion, EXCLUDED.transportadora_id, EXCLUDED.pedidos, EXCLUDED.ultimo_pedido_en)",
        )
        .bind(empresa.valor())
        .bind(columna(|p| p.clave.clone()))
        .bind(columna(|p| p.departamento.clone()))
        .bind(columna(|p| p.ciudad.clone()))
        .bind(propuestas.iter().map(|p| p.municipio).collect::<Vec<Option<i32>>>())
        .bind(columna(|p| p.direccion.clone()))
        .bind(propuestas.iter().map(|p| p.transportadora).collect::<Vec<Option<i16>>>())
        .bind(propuestas.iter().map(|p| a_conteo(p.pedidos)).collect::<Vec<i32>>())
        .bind(columna(|p| p.ultimo.to_string()))
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected())
    }

    async fn borrar_propuestas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ids: &[i64],
    ) -> Result<u64, ErrorPersistencia> {
        let hecho =
            sqlx::query("DELETE FROM envios.oficina_propuesta WHERE empresa_id = $1 AND id = ANY($2)")
                .bind(empresa.valor())
                .bind(ids)
                .execute(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected())
    }

    async fn descartar_propuesta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE envios.oficina_propuesta SET descartada_en = now(), descartada_por = $3 \
             WHERE empresa_id = $1 AND id = $2 AND descartada_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }
}
