//! Productos, precios y proveedores con PostgreSQL (esquema `productos`). La RLS limita cada consulta a
//! la empresa del alcance; además, toda consulta filtra por empresa (defensa en profundidad).

use async_trait::async_trait;
use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{
    PrecioConVigencia, Producto, Proveedor, ProveedorResumen, RepositorioProductos,
};
use crate::dominio::{DatosProducto, DatosProveedor, PrecioPorCantidad};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ProductosPg;

#[derive(sqlx::FromRow)]
struct FilaProducto {
    id: i64,
    nombre: String,
    pais: String,
    especificaciones: Option<String>,
    activo: bool,
    version: i32,
    ids_dropi: Vec<i64>,
    cantidades: Vec<i16>,
    precios: Vec<i64>,
    proveedor_id: Option<i64>,
    proveedor_nombre: Option<String>,
    proveedor_id_externo: Option<String>,
    proveedor_ciudad_bodega: Option<String>,
    proveedor_activo: Option<bool>,
}

impl From<FilaProducto> for Producto {
    fn from(f: FilaProducto) -> Self {
        let proveedor = f
            .proveedor_id
            .zip(f.proveedor_nombre)
            .map(|(id, nombre)| ProveedorResumen {
                id,
                nombre,
                id_externo: f.proveedor_id_externo,
                ciudad_bodega: f.proveedor_ciudad_bodega,
                activo: f.proveedor_activo.unwrap_or_default(),
            });
        Self {
            id: f.id,
            nombre: f.nombre,
            pais: f.pais,
            ids_dropi: f.ids_dropi,
            especificaciones: f.especificaciones,
            proveedor,
            activo: f.activo,
            precios: f
                .cantidades
                .into_iter()
                .zip(f.precios)
                .map(|(cantidad, precio)| PrecioPorCantidad { cantidad, precio })
                .collect(),
            version: f.version,
        }
    }
}

/// Productos de la empresa `$1` con los precios vigentes en la fecha `$2`.
fn consulta_productos(resto: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.nombre, p.pais, p.especificaciones, p.activo, p.version, \
                coalesce((SELECT array_agg(x.id_externo ORDER BY x.id_externo) FROM productos.id_externo x \
                          WHERE x.empresa_id = p.empresa_id AND x.producto_id = p.id), '{{}}') AS ids_dropi, \
                coalesce(v.cantidades, '{{}}') AS cantidades, coalesce(v.precios, '{{}}') AS precios, \
                pv.id AS proveedor_id, pv.nombre AS proveedor_nombre, pv.id_externo AS proveedor_id_externo, \
                pv.ciudad_bodega AS proveedor_ciudad_bodega, pv.activo AS proveedor_activo \
         FROM productos.producto p \
         LEFT JOIN productos.proveedor pv ON pv.empresa_id = p.empresa_id AND pv.id = p.proveedor_id \
         LEFT JOIN LATERAL ( \
           SELECT array_agg(pr.cantidad ORDER BY pr.cantidad) AS cantidades, \
                  array_agg(pr.precio::bigint ORDER BY pr.cantidad) AS precios \
           FROM productos.precio pr \
           WHERE pr.empresa_id = p.empresa_id AND pr.producto_id = p.id AND pr.vigencia @> $2::date) v ON true \
         WHERE p.empresa_id = $1 {resto}"
    ))
}

#[derive(sqlx::FromRow)]
struct FilaPrecio {
    cantidad: i16,
    precio: i64,
    desde: jiff_sqlx::Date,
    hasta: Option<jiff_sqlx::Date>,
}

impl From<FilaPrecio> for PrecioConVigencia {
    fn from(f: FilaPrecio) -> Self {
        Self {
            cantidad: f.cantidad,
            precio: f.precio,
            desde: f.desde.to_jiff(),
            hasta: f.hasta.map(|h| h.to_jiff()),
        }
    }
}

#[derive(sqlx::FromRow)]
struct FilaProveedor {
    id: i64,
    nombre: String,
    id_externo: Option<String>,
    ciudad_bodega: Option<String>,
    contacto: Option<String>,
    notas: Option<String>,
    activo: bool,
    version: i32,
    productos: i64,
}

impl From<FilaProveedor> for Proveedor {
    fn from(f: FilaProveedor) -> Self {
        Self {
            id: f.id,
            nombre: f.nombre,
            id_externo: f.id_externo,
            ciudad_bodega: f.ciudad_bodega,
            contacto: f.contacto,
            notas: f.notas,
            activo: f.activo,
            version: f.version,
            productos: f.productos,
        }
    }
}

/// Proveedores de la empresa `$1`, con cuántos productos tiene cada uno.
fn consulta_proveedores(resto: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!(
        "SELECT pv.id, pv.nombre, pv.id_externo, pv.ciudad_bodega, pv.contacto, pv.notas, pv.activo, pv.version, \
                (SELECT count(*) FROM productos.producto p \
                 WHERE p.empresa_id = pv.empresa_id AND p.proveedor_id = pv.id) AS productos \
         FROM productos.proveedor pv \
         WHERE pv.empresa_id = $1 {resto}"
    ))
}

/// Los precios nuevos como dos listas para `unnest`.
fn columnas(precios: &[PrecioPorCantidad]) -> (Vec<i16>, Vec<i64>) {
    precios.iter().map(|p| (p.cantidad, p.precio)).unzip()
}

#[async_trait]
impl RepositorioProductos<UnidadDeTrabajo> for ProductosPg {
    async fn productos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        hoy: Date,
        incluir_inactivos: bool,
    ) -> Result<Vec<Producto>, ErrorPersistencia> {
        let filas: Vec<FilaProducto> = sqlx::query_as(consulta_productos(
            "AND (p.activo OR $3) ORDER BY nucleo.normalizar(p.nombre)",
        ))
        .bind(empresa.valor())
        .bind(hoy.to_sqlx())
        .bind(incluir_inactivos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn producto(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        hoy: Date,
    ) -> Result<Option<Producto>, ErrorPersistencia> {
        let fila: Option<FilaProducto> = sqlx::query_as(consulta_productos("AND p.id = $3"))
            .bind(empresa.valor())
            .bind(hoy.to_sqlx())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn crear_producto(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        datos: &DatosProducto,
        por: IdUsuario,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO productos.producto \
               (empresa_id, nombre, especificaciones, proveedor_id, activo, actualizado_por, pais) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&datos.nombre)
        .bind(datos.especificaciones.as_deref())
        .bind(datos.proveedor)
        .bind(datos.activo)
        .bind(por.valor())
        .bind(&datos.pais)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn editar_producto(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosProducto,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE productos.producto \
             SET nombre = $3, especificaciones = $4, proveedor_id = $5, activo = $6, actualizado_por = $7, \
                 pais = $9, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $8",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(&datos.nombre)
        .bind(datos.especificaciones.as_deref())
        .bind(datos.proveedor)
        .bind(datos.activo)
        .bind(por.valor())
        .bind(version)
        .bind(&datos.pais)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }

    async fn reemplazar_ids(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        producto: i64,
        ids: &[i64],
    ) -> Result<Vec<(i64, String)>, ErrorPersistencia> {
        sqlx::query("DELETE FROM productos.id_externo WHERE empresa_id = $1 AND producto_id = $2")
            .bind(empresa.valor())
            .bind(producto)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        // Van con el país del producto (ya guardado): el mismo número puede ser otro producto en otro país.
        // Los que no se guardaron ya eran de otro producto de ese país: se devuelven con su nombre. Si otra
        // persona lo guardó en este mismo instante, la consulta aún no lo ve (`LEFT JOIN`): igual se devuelve.
        sqlx::query_as(
            "WITH entrada AS (SELECT DISTINCT unnest($3::bigint[]) AS id_externo), \
                  del_producto AS (SELECT pais FROM productos.producto WHERE empresa_id = $1 AND id = $2), \
                  guardados AS ( \
                    INSERT INTO productos.id_externo (empresa_id, pais, id_externo, producto_id) \
                    SELECT $1, d.pais, e.id_externo, $2 FROM entrada e CROSS JOIN del_producto d \
                    ON CONFLICT (empresa_id, pais, id_externo) DO NOTHING \
                    RETURNING id_externo) \
             SELECT e.id_externo, coalesce(p.nombre, 'otro producto') AS nombre \
             FROM entrada e \
             LEFT JOIN productos.id_externo x \
               ON x.empresa_id = $1 AND x.pais = (SELECT pais FROM del_producto) AND x.id_externo = e.id_externo \
             LEFT JOIN productos.producto p ON p.empresa_id = x.empresa_id AND p.id = x.producto_id \
             WHERE e.id_externo NOT IN (SELECT id_externo FROM guardados) \
             ORDER BY e.id_externo",
        )
        .bind(empresa.valor())
        .bind(producto)
        .bind(ids)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn reemplazar_precios(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        producto: i64,
        precios: &[PrecioPorCantidad],
        hoy: Date,
        por: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        let (cantidades, valores) = columnas(precios);
        // En tres pasos y en este orden: la restricción de vigencias sin solape se revisa fila a fila.
        // 1. El vigente que cambia o se quita y empezó hoy se borra (fue una corrección del mismo día).
        // 2. El vigente que cambia o se quita y empezó antes termina ayer.
        let sigue = "EXISTS (SELECT 1 FROM unnest($4::smallint[], $5::bigint[]) AS n(cantidad, precio) \
                             WHERE n.cantidad = pr.cantidad AND n.precio = pr.precio)";
        for paso in [
            format!(
                "DELETE FROM productos.precio pr \
                 WHERE pr.empresa_id = $1 AND pr.producto_id = $2 AND pr.vigencia @> $3::date \
                   AND lower(pr.vigencia) = $3::date AND NOT {sigue}"
            ),
            format!(
                "UPDATE productos.precio pr SET vigencia = daterange(lower(pr.vigencia), $3::date) \
                 WHERE pr.empresa_id = $1 AND pr.producto_id = $2 AND pr.vigencia @> $3::date \
                   AND lower(pr.vigencia) < $3::date AND NOT {sigue}"
            ),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(paso))
                .bind(empresa.valor())
                .bind(producto)
                .bind(hoy.to_sqlx())
                .bind(&cantidades)
                .bind(&valores)
                .execute(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        }
        // 3. Los nuevos (o cambiados) rigen desde hoy.
        sqlx::query(
            "INSERT INTO productos.precio (empresa_id, producto_id, cantidad, precio, vigencia, creado_por) \
             SELECT $1, $2, n.cantidad, n.precio, daterange($3::date, NULL), $6 \
             FROM unnest($4::smallint[], $5::bigint[]) AS n(cantidad, precio) \
             WHERE NOT EXISTS (SELECT 1 FROM productos.precio pr \
                               WHERE pr.empresa_id = $1 AND pr.producto_id = $2 AND pr.cantidad = n.cantidad \
                                 AND pr.vigencia @> $3::date)",
        )
        .bind(empresa.valor())
        .bind(producto)
        .bind(hoy.to_sqlx())
        .bind(&cantidades)
        .bind(&valores)
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn historial_de_precios(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        producto: i64,
    ) -> Result<Vec<PrecioConVigencia>, ErrorPersistencia> {
        let filas: Vec<FilaPrecio> = sqlx::query_as(
            "SELECT cantidad, precio::bigint AS precio, lower(vigencia) AS desde, upper(vigencia) - 1 AS hasta \
             FROM productos.precio \
             WHERE empresa_id = $1 AND producto_id = $2 \
             ORDER BY cantidad, lower(vigencia) DESC",
        )
        .bind(empresa.valor())
        .bind(producto)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn proveedores(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        incluir_inactivos: bool,
    ) -> Result<Vec<Proveedor>, ErrorPersistencia> {
        let filas: Vec<FilaProveedor> = sqlx::query_as(consulta_proveedores(
            "AND (pv.activo OR $2) ORDER BY nucleo.normalizar(pv.nombre)",
        ))
        .bind(empresa.valor())
        .bind(incluir_inactivos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn proveedor(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Proveedor>, ErrorPersistencia> {
        let fila: Option<FilaProveedor> = sqlx::query_as(consulta_proveedores("AND pv.id = $2"))
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn crear_proveedor(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        datos: &DatosProveedor,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO productos.proveedor \
               (empresa_id, nombre, id_externo, ciudad_bodega, contacto, notas, activo) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&datos.nombre)
        .bind(datos.id_externo.as_deref())
        .bind(datos.ciudad_bodega.as_deref())
        .bind(datos.contacto.as_deref())
        .bind(datos.notas.as_deref())
        .bind(datos.activo)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn editar_proveedor(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosProveedor,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE productos.proveedor \
             SET nombre = $3, id_externo = $4, ciudad_bodega = $5, contacto = $6, notas = $7, activo = $8, \
                 version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $9",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(&datos.nombre)
        .bind(datos.id_externo.as_deref())
        .bind(datos.ciudad_bodega.as_deref())
        .bind(datos.contacto.as_deref())
        .bind(datos.notas.as_deref())
        .bind(datos.activo)
        .bind(version)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }
}

pub(crate) async fn reconocer(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pais: &str,
    lineas: &[(Option<i64>, &str)],
) -> Result<Vec<Option<i64>>, ErrorPersistencia> {
    if lineas.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Option<i64>> = lineas.iter().map(|(id, _)| *id).collect();
    let nombres: Vec<&str> = lineas.iter().map(|(_, n)| *n).collect();
    sqlx::query_scalar(
        "SELECT coalesce( \
           (SELECT x.producto_id FROM productos.id_externo x \
            WHERE x.empresa_id = $1 AND x.pais = $4 AND x.id_externo = l.id), \
           (SELECT p.id FROM productos.producto p \
            WHERE p.empresa_id = $1 AND p.pais = $4 AND nucleo.normalizar(p.nombre) = nucleo.normalizar(l.nombre))) \
         FROM unnest($2::bigint[], $3::text[]) WITH ORDINALITY AS l(id, nombre, n) ORDER BY l.n",
    )
    .bind(empresa.valor())
    .bind(&ids)
    .bind(&nombres)
    .bind(pais)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

pub(crate) async fn nombres(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, String>, ErrorPersistencia> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let filas: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, nombre FROM productos.producto WHERE empresa_id = $1 AND id = ANY($2)")
            .bind(empresa.valor())
            .bind(ids)
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().collect())
}

pub(crate) async fn catalogo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<crate::api::ProductoDelCatalogo>, ErrorPersistencia> {
    let filas: Vec<(i64, String, String, bool)> = sqlx::query_as(
        "SELECT id, pais, nombre, activo FROM productos.producto WHERE empresa_id = $1 \
         ORDER BY nucleo.normalizar(nombre), id",
    )
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(id, pais, nombre, activo)| crate::api::ProductoDelCatalogo {
            id,
            pais,
            nombre,
            activo,
        })
        .collect())
}

pub(crate) async fn precios_en(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    consultas: &[(i64, u32, Date)],
) -> Result<Vec<Option<i64>>, ErrorPersistencia> {
    if consultas.is_empty() {
        return Ok(Vec::new());
    }
    let productos: Vec<i64> = consultas.iter().map(|(p, _, _)| *p).collect();
    let cantidades: Vec<i32> = consultas
        .iter()
        .map(|(_, n, _)| i32::try_from(*n).unwrap_or(i32::MAX))
        .collect();
    let dias: Vec<jiff_sqlx::Date> = consultas.iter().map(|(_, _, d)| d.to_sqlx()).collect();
    let filas: Vec<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT q.orden, (SELECT pr.precio::bigint FROM productos.precio pr \
                          WHERE pr.empresa_id = $1 AND pr.producto_id = q.producto AND pr.cantidad = q.cantidad \
                            AND pr.vigencia @> q.dia) \
         FROM unnest($2::bigint[], $3::integer[], $4::date[]) WITH ORDINALITY AS q(producto, cantidad, dia, orden) \
         ORDER BY q.orden",
    )
    .bind(empresa.valor())
    .bind(&productos)
    .bind(&cantidades)
    .bind(&dias)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(|(_, precio)| precio).collect())
}

#[derive(sqlx::FromRow)]
struct FilaFicha {
    id: i64,
    nombre: String,
    especificaciones: Option<String>,
    activo: bool,
    proveedor: Option<String>,
    ciudad_bodega: Option<String>,
    cantidades: Vec<i16>,
    precios: Vec<i64>,
}

pub(crate) async fn fichas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
    hoy: Date,
) -> Result<Vec<crate::api::FichaDeProducto>, ErrorPersistencia> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let filas: Vec<FilaFicha> = sqlx::query_as(
        "SELECT p.id, p.nombre, p.especificaciones, p.activo, v.nombre AS proveedor, v.ciudad_bodega, \
                coalesce(array_agg(pr.cantidad ORDER BY pr.cantidad) FILTER (WHERE pr.id IS NOT NULL), '{}') AS cantidades, \
                coalesce(array_agg(pr.precio::bigint ORDER BY pr.cantidad) FILTER (WHERE pr.id IS NOT NULL), '{}') AS precios \
         FROM productos.producto p \
         LEFT JOIN productos.proveedor v ON v.empresa_id = p.empresa_id AND v.id = p.proveedor_id \
         LEFT JOIN productos.precio pr ON pr.empresa_id = p.empresa_id AND pr.producto_id = p.id AND pr.vigencia @> $3 \
         WHERE p.empresa_id = $1 AND p.id = ANY($2) \
         GROUP BY p.id, v.id ORDER BY p.nombre",
    )
    .bind(empresa.valor())
    .bind(ids)
    .bind(hoy.to_sqlx())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|f| crate::api::FichaDeProducto {
            id: f.id,
            nombre: f.nombre,
            especificaciones: f.especificaciones,
            activo: f.activo,
            proveedor: f.proveedor,
            ciudad_bodega: f.ciudad_bodega,
            precios: f
                .cantidades
                .into_iter()
                .zip(f.precios)
                .map(|(n, precio)| (u32::try_from(n).unwrap_or(0), precio))
                .collect(),
        })
        .collect())
}
