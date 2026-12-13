//! ENV-09 · Las direcciones de los pedidos con una frase («reclama en oficina»), agrupadas, para que `envios` cuente
//! los usos de sus oficinas y proponga otras (por `api.rs`, con la RLS y el filtro por empresa).

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::DireccionAgrupada;

#[derive(sqlx::FromRow)]
struct FilaDireccion {
    direccion: String,
    departamento: String,
    ciudad: String,
    municipio_id: Option<i32>,
    transportadora_id: Option<i16>,
    pedidos: i64,
    ultimo: jiff_sqlx::Timestamp,
}

/// Ver [`crate::api::direcciones_con`]. Recorre los pedidos guardados de la empresa (unos miles: los de 3 meses).
pub(crate) async fn direcciones_con(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    frases: &[String],
) -> Result<Vec<DireccionAgrupada>, ErrorPersistencia> {
    if frases.is_empty() {
        return Ok(Vec::new());
    }
    let filas: Vec<FilaDireccion> = sqlx::query_as(
        "SELECT (array_agg(p.direccion ORDER BY p.creado_en_origen DESC, p.id DESC))[1] AS direccion, \
                (array_agg(p.departamento ORDER BY p.creado_en_origen DESC, p.id DESC))[1] AS departamento, \
                (array_agg(p.ciudad ORDER BY p.creado_en_origen DESC, p.id DESC))[1] AS ciudad, \
                p.municipio_id, p.transportadora_id, count(*) AS pedidos, max(p.creado_en_origen) AS ultimo \
         FROM pedidos.pedido p \
         WHERE p.empresa_id = $1 AND p.retirado_en IS NULL \
           AND EXISTS (SELECT 1 FROM unnest($2::text[]) f WHERE strpos(nucleo.normalizar(p.direccion), f) > 0) \
         GROUP BY nucleo.normalizar(p.direccion), p.municipio_id, nucleo.normalizar(p.departamento), \
                  nucleo.normalizar(p.ciudad), p.transportadora_id",
    )
    .bind(empresa.valor())
    .bind(frases)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|f| DireccionAgrupada {
            direccion: f.direccion,
            departamento: f.departamento,
            ciudad: f.ciudad,
            municipio: f.municipio_id,
            transportadora: f.transportadora_id,
            pedidos: u32::try_from(f.pedidos).unwrap_or(u32::MAX),
            ultimo: f.ultimo.to_jiff(),
        })
        .collect())
}
